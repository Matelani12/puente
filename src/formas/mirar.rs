//! Órdenes para hacer un adaptador sin escribir archivos: ver los números que guarda el
//! bloque que se mira, y darle nombre a uno.
use super::{Todo, adaptador, puro, todo};
use mod_api::{LevelRef, PlayerRef, ServerHost};
use puro::Numero;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

const LEJOS: f64 = 8.0;
const LINEAS: usize = 20;

type Vistos = BTreeMap<String, Numero>;

/// Lo último que miró cada jugador, para decir qué cambió.
static ANTES: Mutex<BTreeMap<u128, (LevelRef, [i32; 3], Vistos)>> = Mutex::new(BTreeMap::new());

pub fn olvidar() {
    ANTES.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn archivo(host: &dyn ServerHost) -> PathBuf {
    host.instance_dir().join("sunrise-mods").join("puente-adaptadores.json")
}

struct Mirado {
    nivel: LevelRef,
    pos: [i32; 3],
    bloque: String,
    numeros: Vistos,
}

fn mirado(host: &mut dyn ServerHost, jugador: PlayerRef) -> Result<Mirado, String> {
    let e = jugador.entity();
    let hit = e.pick(host, LEJOS, false).filter(|h| !h.miss).ok_or("Mira un bloque de cerca y repite la orden")?;
    let (nivel, pos) = (e.level(host).ok_or("Mira un bloque de cerca y repite la orden")?, hit.block);
    let bloque = nivel.block_state(host, pos).and_then(|s| s.block().id(host).map(str::to_owned)).unwrap_or_default();
    let texto = adaptador::todo_lo_que_guarda(host, (nivel, pos)).ok_or_else(|| format!("{bloque} no guarda datos"))?;
    Ok(Mirado { nivel, pos, bloque, numeros: puro::numeros_de(&texto) })
}

/// La cantidad que ya sale de ese dato.
fn ya_es<'a>(t: &'a Todo, bloque: &str, dato: &str) -> Option<&'a str> {
    let camino: Vec<&str> = dato.split('.').collect();
    let es = |a: &puro::Adaptador| a.dato == camino && a.bloques.iter().any(|b| b == bloque);
    t.cantidades.iter().find(|(_, c)| c.adaptador.as_ref().is_some_and(es)).map(|(n, _)| n.as_str())
}

pub fn mira(host: &mut dyn ServerHost, jugador: PlayerRef) -> Result<Vec<String>, String> {
    let m = mirado(host, jugador)?;
    let t = todo(host)?;
    if m.numeros.is_empty() {
        return Ok(vec![format!("{} no guarda ningún número", m.bloque)]);
    }
    let antes = ANTES.lock().unwrap_or_else(|e| e.into_inner()).insert(jugador.uuid(), (m.nivel, m.pos, m.numeros.clone()));
    let antes = antes.filter(|a| a.0 == m.nivel && a.1 == m.pos).map(|a| a.2);
    let mut lineas = vec![format!("Números que guarda {}:", m.bloque)];
    for (dato, n) in m.numeros.iter().take(LINEAS) {
        let cambio = antes.as_ref().and_then(|a| a.get(dato)).filter(|a| *a != n).map_or_else(String::new, |a| format!(" (antes {})", a.valor));
        let nombre = ya_es(&t, &m.bloque, dato).map_or_else(String::new, |q| format!(" → {q}"));
        lineas.push(format!(" {dato} = {}{cambio}{nombre}", n.valor));
    }
    if m.numeros.len() > LINEAS {
        lineas.push(format!("… y {} más", m.numeros.len() - LINEAS));
    }
    lineas.push("Usa el bloque y repite la orden: el número que cambie es el que buscas".to_owned());
    lineas.push("Luego: /puente adapta <dato> <nombre> <máximo>".to_owned());
    Ok(lineas)
}

pub fn adapta(host: &mut dyn ServerHost, jugador: PlayerRef, orden: &str) -> Result<Vec<String>, String> {
    let (dato, nombre, max) = puro::leer_adapta(orden)?;
    let m = mirado(host, jugador)?;
    if !m.numeros.contains_key(&dato) {
        return Err(format!("{} no guarda un número llamado «{dato}». Mira /puente mira", m.bloque));
    }
    if let Some(q) = ya_es(&*todo(host)?, &m.bloque, &dato) {
        return Err(format!("ese dato ya es {q}: usa ese nombre"));
    }
    cambiar(host, |t| puro::con_adaptador(t, &nombre, &m.bloque, &dato, max))?;
    let mut lineas = vec![format!("Hecho: {dato} de {} ahora es {nombre}", m.bloque)];
    if max.is_none() {
        lineas.push("No dijiste un máximo: el bloque podría llenarse de más".to_owned());
    }
    lineas.push(format!("Ejemplo: /puente convierte {nombre} puente:energia 1 10"));
    Ok(lineas)
}

pub fn olvida(host: &mut dyn ServerHost, nombre: &str) -> Result<Vec<String>, String> {
    let nombre = puro::nombre_mio(nombre)?;
    cambiar(host, |t| puro::sin_adaptador(t, &nombre))?;
    Ok(vec![format!("Quitado: {nombre}")])
}

fn cambiar(host: &mut dyn ServerHost, cambio: impl FnOnce(Option<&str>) -> Result<String, String>) -> Result<(), String> {
    let archivo = archivo(host);
    let nuevo = cambio(super::leer_texto(&archivo)?.as_deref())?;
    super::escribir_texto(&archivo, &nuevo)?;
    super::parar();
    Ok(())
}
