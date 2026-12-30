//! Formas comunes y reglas, fuera del núcleo: junta lo que cada mod dice que tiene
//! (cantidades, sucesos, valores) y hace lo que mandan las reglas escritas en datos.
//! Habla con los mods solo por la puerta. No conoce a ninguno (ver CONTRATO.md).
mod adaptador;
pub mod conectar;
pub mod conversor;
pub mod juego;
pub mod jugador;
pub mod mirar;
pub mod panel;
pub mod precio;
pub mod puro;

use crate::auto;
use crate::idioma::decir;
use crate::menu::puro::{Parejas, mod_de, unir};
use crate::nucleo::{self, puro::Peticion};
use mod_api::{ActiveEffect, Direction, LevelRef, PlayerRef, ServerHost};
use puro::{Cantidad, Condicion, Conversion, Cuando, Donde, Reaccion, Regla};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub const CARPETA: &str = "puente/reglas";
pub const CARPETA_ADAPTADORES: &str = "puente/adaptadores";
const FIRMA: &str = "puente:cantidad";
/// Lee o suma cualquier cantidad por su nombre, sin saber de qué mod es.
const SERVICIO: &str = "puente:cantidad";
/// Apagar este tipo en las excepciones apaga todas las reglas.
const REGLA: &str = "puente:regla";
const VALOR_DE: &str = "puente:valor_de";

/// Los archivos de reglas de todos los mods y datapacks, según se van recargando.
pub static REGLAS_NUEVAS: auto::Nuevos = Mutex::new(BTreeMap::new());
pub static ADAPTADORES_NUEVOS: auto::Nuevos = Mutex::new(BTreeMap::new());

struct Puesta {
    nombre: String,
    /// Su número en el archivo del usuario.
    mia: Option<usize>,
    regla: Result<Regla, String>,
    /// Lo que nombra y ningún mod puesto ofrece: mientras falte algo, no se hace.
    faltan: Vec<String>,
}

impl Puesta {
    fn en_marcha(&self) -> Option<&Regla> {
        self.regla.as_ref().ok().filter(|_| self.faltan.is_empty())
    }
}

#[derive(Default)]
struct Todo {
    repetir: Option<Instant>,
    generacion: u64,
    cantidades: BTreeMap<String, Cantidad>,
    /// nombre → título
    sucesos: BTreeMap<String, String>,
    valores: BTreeMap<String, (String, BTreeMap<String, i64>)>,
    reglas: Vec<Puesta>,
    /// Las que el usuario apagó, para poder encenderlas.
    apagadas: Vec<Puesta>,
    fallos: Vec<String>,
}

static TODO: Mutex<Option<Arc<Todo>>> = Mutex::new(None);

fn guardado() -> MutexGuard<'static, Option<Arc<Todo>>> {
    TODO.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn parar() {
    *guardado() = None;
    adaptador::olvidar();
    mirar::olvidar();
    conectar::olvidar();
}

/// Cambió un archivo del usuario: se vuelve a leer todo.
fn releer() {
    *guardado() = None;
    adaptador::olvidar();
}

/// Dónde se lee o se suma: un jugador, un sitio del mundo, o los dos.
#[derive(Clone, Debug, Default)]
pub struct Sitio {
    pub jugador: Option<PlayerRef>,
    pub lugar: Option<(LevelRef, [i32; 3])>,
    pub lado: Option<Direction>,
}

fn archivo_del_usuario(host: &dyn ServerHost) -> PathBuf {
    host.instance_dir().join("sunrise-mods").join(puro::DEL_USUARIO)
}

fn texto_del_usuario(host: &dyn ServerHost) -> Result<Option<String>, String> {
    leer_texto(&archivo_del_usuario(host))
}

pub fn escribir_texto(archivo: &Path, texto: &str) -> Result<(), String> {
    if let Some(carpeta) = archivo.parent() {
        std::fs::create_dir_all(carpeta).map_err(|e| e.to_string())?;
    }
    // Primero aparte y luego se cambia: si el teléfono cierra el juego a medias, queda el viejo entero.
    let aparte = archivo.with_extension("json.nuevo");
    std::fs::write(&aparte, texto).and_then(|()| std::fs::rename(&aparte, archivo)).map_err(|e| e.to_string())
}

pub fn leer_texto(archivo: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(archivo) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

// ---- Juntar lo que hay ----

fn todo(host: &mut dyn ServerHost) -> Result<Arc<Todo>, String> {
    let generacion = nucleo::generacion(&puro::FORMAS).ok_or("el puente aún no está listo")?;
    if let Some(t) = guardado().as_ref().filter(|t| t.generacion == generacion && t.repetir.is_none_or(|cuando| Instant::now() < cuando)) {
        return Ok(t.clone());
    }
    let mut t = Todo { generacion, ..Todo::default() };
    for forma in puro::FORMAS {
        let respuesta = nucleo::puerta(host, "datos", &json!({"tipo": forma, "version": [1, 0]}).to_string())?;
        let respuesta: Value = serde_json::from_str(&respuesta).map_err(|e| e.to_string())?;
        // A algún mod le falló: se usa lo que hay y se pregunta otra vez dentro de un rato.
        if respuesta["completas"] == false {
            t.repetir = Some(Instant::now() + Duration::from_secs(30));
        }
        for e in respuesta["entradas"].as_array().into_iter().flatten() {
            let nombre = format!("{}:{}", e["origen"].as_str().unwrap_or("?"), e["id"].as_str().unwrap_or("?"));
            if let Err(error) = t.sumar_forma(forma, &nombre, &e["valor"]) {
                t.fallos.push(format!("{nombre}: {error}"));
            }
        }
    }
    t.leer_adaptadores(host);
    // Tras una recarga se vuelve a probar con todos.
    static VISTA: AtomicU64 = AtomicU64::new(u64::MAX);
    if VISTA.swap(generacion, Ordering::Relaxed) != generacion {
        adaptador::olvidar();
    }
    t.leer_reglas(host);
    for fallo in &t.fallos {
        log::warn!("puente: {fallo}");
    }
    log::info!(
        "puente: formas: {} cantidades, {} sucesos, {} valores; {} reglas, {} con fallos",
        t.cantidades.len(),
        t.sucesos.len(),
        t.valores.len(),
        t.reglas.len(),
        t.reglas.iter().filter(|r| r.regla.is_err()).count()
    );
    let t = Arc::new(t);
    *guardado() = Some(t.clone());
    Ok(t)
}

impl Todo {
    fn sumar_forma(&mut self, forma: &str, nombre: &str, v: &Value) -> Result<(), String> {
        match forma {
            puro::SUCESO => {
                let titulo = v["nombre"].as_str().ok_or("falta «nombre»")?;
                self.sucesos.insert(nombre.to_owned(), titulo.to_owned());
            }
            puro::VALOR_OBJETO => {
                let (titulo, mut tabla, calcular) = puro::leer_tabla(v)?;
                if calcular {
                    tabla = puro::completar_valores(&tabla, &auto::recetas_que_se_entienden(), &auto::crudos());
                }
                self.valores.insert(nombre.to_owned(), (titulo, tabla));
            }
            _ => {
                let cantidad = puro::leer_cantidad(forma, v)?;
                if self.cantidades.contains_key(nombre) {
                    return Err("está en dos formas a la vez; vale la primera".to_owned());
                }
                self.cantidades.insert(nombre.to_owned(), cantidad);
            }
        }
        Ok(())
    }

    /// Si el mod ya ofrece esa cantidad él mismo, vale la suya.
    fn leer_adaptadores(&mut self, host: &dyn ServerHost) {
        let mut todos: Vec<(String, String)> =
            auto::nuevos(&ADAPTADORES_NUEVOS).into_iter().map(|(n, b)| (n, String::from_utf8_lossy(&b).into_owned())).collect();
        match leer_texto(&mirar::archivo(host)).and_then(|t| puro::adaptadores_del_usuario(t.as_deref())) {
            Ok(mios) => todos.extend(mios.into_iter().map(|(n, v)| (n, v.to_string()))),
            Err(e) => self.fallos.push(e),
        }
        for (nombre, texto) in todos {
            let c = match puro::leer_adaptador(&texto) {
                Ok(c) => c,
                Err(e) => {
                    self.fallos.push(format!("adaptador {nombre}: {e}"));
                    continue;
                }
            };
            if c.adaptador.iter().flat_map(|a| a.bloques()).any(|b| nucleo::mod_apagado(mod_de(b))) {
                continue;
            }
            // Con dos nombres, el mismo dato burlaría la cuenta de las vueltas.
            let otro = self.cantidades.iter().find(|(_, x)| x.adaptador.as_ref().zip(c.adaptador.as_ref()).is_some_and(|(x, a)| x.choca(a)));
            if let Some((otro, _)) = otro {
                self.fallos.push(format!("adaptador {nombre}: ese dato ya es {otro}"));
                continue;
            }
            self.cantidades.entry(nombre).or_insert(c);
        }
    }

    /// Primero las del usuario: si dos chocan, gana la suya.
    fn leer_reglas(&mut self, host: &dyn ServerHost) {
        if nucleo::apagado(REGLA) {
            return;
        }
        let mut archivos: Vec<(String, bool, String)> = Vec::new();
        match texto_del_usuario(host) {
            Ok(Some(t)) => archivos.push((puro::DEL_USUARIO.to_owned(), true, t)),
            Ok(None) => {}
            Err(e) => self.fallos.push(format!("puente-reglas.json: {e}")),
        }
        for (nombre, bytes) in auto::nuevos(&REGLAS_NUEVAS) {
            archivos.push((nombre, false, String::from_utf8_lossy(&bytes).into_owned()));
        }
        let (mut apagadas, mut vueltas) = (BTreeSet::new(), puro::Vueltas::default());
        for (archivo, mia, texto) in archivos {
            let (reglas, apagar) = match puro::leer_archivo(&texto) {
                Ok(x) => x,
                Err(e) => {
                    self.fallos.push(format!("reglas de {archivo}: {e}"));
                    continue;
                }
            };
            if mia {
                apagadas.extend(apagar);
            }
            let varias = reglas.len() > 1;
            for (i, regla) in reglas.into_iter().enumerate() {
                let nombre = if varias || mia { format!("{archivo}#{}", i + 1) } else { archivo.clone() };
                if self.reglas.len() == puro::REGLAS {
                    self.fallos.push(format!("hay más de {} reglas; las demás no se usan", puro::REGLAS));
                    return;
                }
                if apagadas.contains(&nombre) || apagadas.contains(&archivo) {
                    let faltan = regla.as_ref().map_or_else(|_| Vec::new(), |r| self.faltan(r));
                    self.apagadas.push(Puesta { nombre, mia: mia.then_some(i + 1), regla, faltan });
                    continue;
                }
                let regla = regla.and_then(|r| self.revisar(&r).and_then(|()| vueltas.admitir(&r)).map(|()| r));
                let faltan = regla.as_ref().map_or_else(|_| Vec::new(), |r| self.faltan(r));
                self.reglas.push(Puesta { nombre, mia: mia.then_some(i + 1), regla, faltan });
            }
        }
    }

    /// Lo que no depende de que el otro mod esté: el conversor solo une cosas con sitio.
    fn revisar(&self, regla: &Regla) -> Result<(), String> {
        let Regla::Conversion(c) = regla else { return Ok(()) };
        match [&c.de, &c.a].into_iter().find(|q| self.cantidades.get(*q).is_some_and(|x| x.donde == Donde::Jugador)) {
            Some(q) => Err(format!("{q} es del jugador: para eso usa «paga» y «suma»")),
            None => Ok(()),
        }
    }

    /// Lo que la regla nombra y ningún mod puesto ofrece.
    fn faltan(&self, regla: &Regla) -> Vec<String> {
        let (cantidades, suceso, valores) = regla.necesita();
        let mut faltan: Vec<String> =
            cantidades.into_iter().filter(|q| !self.cantidades.contains_key(*q) && !juego::es_del_juego(q)).map(str::to_owned).collect();
        faltan.extend(suceso.filter(|s| !self.sucesos.contains_key(*s)).map(str::to_owned));
        faltan.extend(valores.into_iter().filter(|v| !self.valores.contains_key(*v)).map(str::to_owned));
        faltan
    }

    fn valor_de(&self, valor: &str, objeto: &str) -> Option<i64> {
        self.valores.get(valor)?.1.get(objeto).copied()
    }

    /// Si la regla toca algo que se lee con un adaptador.
    fn adaptada(&self, c: &Conversion) -> bool {
        [&c.de, &c.a].into_iter().any(|q| self.cantidades.get(q).is_some_and(|x| x.adaptador.is_some()))
    }

    fn titulo(&self, nombre: &str) -> String {
        self.cantidades.get(nombre).map_or_else(|| nombre.to_owned(), |c| c.titulo.clone())
    }
}

// ---- Leer y sumar cantidades ----

fn peticion(host: &mut dyn ServerHost, nombre: &str, c: &Cantidad, sitio: &Sitio, mas: Value) -> Result<Option<Value>, String> {
    let mut args = mas;
    args["nombre"] = json!(nombre);
    match (c.donde, sitio.jugador, sitio.lugar) {
        (Donde::Jugador, Some(j), _) => args["jugador"] = json!(juego::texto_de_uuid(j.uuid())),
        (Donde::Lugar, _, Some((nivel, pos))) => {
            args["dimension"] = json!(juego::dimension(host, nivel));
            args["pos"] = json!(pos);
            if let Some(lado) = sitio.lado {
                args["lado"] = json!(juego::nombre_de_lado(lado));
            }
        }
        // Un suceso sin jugador no puede tocar algo de un jugador, y al revés.
        _ => return Ok(None),
    }
    let texto = nucleo::puerta(
        host,
        "servicio",
        &json!({"nombre": c.servicio, "firma": FIRMA, "version": [1, 0], "origen": "puente", "args": args}).to_string(),
    )?;
    serde_json::from_str(&texto).map(Some).map_err(|e| e.to_string())
}

/// Cuánto hay ahí y el máximo; `None` si ahí no hay de eso.
fn leer(host: &mut dyn ServerHost, t: &Todo, nombre: &str, sitio: &Sitio) -> Result<Option<(i64, Option<i64>)>, String> {
    if let Some(r) = juego::leer(host, nombre, sitio) {
        return r;
    }
    let Some(c) = t.cantidades.get(nombre) else { return Ok(None) };
    if let Some(a) = &c.adaptador {
        return Ok(adaptador::leer(host, nombre, a, sitio));
    }
    match peticion(host, nombre, c, sitio, json!({"op": "leer"}))? {
        Some(v) => puro::leer_respuesta(&v).map_err(|e| format!("{nombre}: {e}")),
        None => Ok(None),
    }
}

/// Suma (o quita, en negativo) y devuelve lo que de verdad cambió.
fn sumar(host: &mut dyn ServerHost, t: &Todo, nombre: &str, sitio: &Sitio, n: i64, simular: bool) -> Result<i64, String> {
    let n = n.clamp(-puro::TOPE, puro::TOPE);
    if n == 0 {
        return Ok(0);
    }
    if let Some(r) = juego::sumar(host, nombre, sitio, n, simular) {
        return r;
    }
    let Some(c) = t.cantidades.get(nombre) else { return Ok(0) };
    if let Some(a) = &c.adaptador {
        return Ok(adaptador::sumar(host, nombre, a, sitio, n, simular));
    }
    match peticion(host, nombre, c, sitio, json!({"op": "sumar", "cantidad": n, "simular": simular}))? {
        Some(v) => puro::leer_sumado(&v, n).map_err(|e| format!("{nombre}: {e}")),
        None => Ok(0),
    }
}

/// Deshace algo ya hecho. Si el otro mod no lo admite de vuelta, se cuenta.
fn devolver(host: &mut dyn ServerHost, t: &Todo, nombre: &str, sitio: &Sitio, n: i64) -> bool {
    let vuelto = nucleo::puro::con_una_llamada_mas(|| sumar(host, t, nombre, sitio, n, false)).unwrap_or(0);
    if vuelto != n {
        nucleo::anotar(format!("{nombre} no aceptó deshacer un cambio: faltan {}", n - vuelto));
    }
    vuelto == n
}

// ---- Hacer lo que mandan las reglas ----

thread_local! {
    /// Las reglas que se están haciendo: ninguna se dispara a sí misma.
    static HACIENDO: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct Haciendo;

impl Haciendo {
    fn abrir(nombre: &str) -> Option<Haciendo> {
        HACIENDO.with_borrow_mut(|h| {
            if h.iter().any(|x| x == nombre) {
                return None;
            }
            h.push(nombre.to_owned());
            Some(Haciendo)
        })
    }
}

impl Drop for Haciendo {
    fn drop(&mut self) {
        HACIENDO.with_borrow_mut(|h| {
            h.pop();
        });
    }
}

/// Ocurrió algo: se hacen las reglas que lo esperaban.
pub fn ocurrir(host: &mut dyn ServerHost, suceso: &str, valor: &Value, sitio: &Sitio) {
    let Ok(t) = todo(host) else { return };
    hacer(host, &t, &|c| matches!(c, Cuando::Suceso(s) if s == suceso), valor, sitio);
}

fn hacer(host: &mut dyn ServerHost, t: &Todo, toca: &dyn Fn(&Cuando) -> bool, valor: &Value, sitio: &Sitio) {
    for p in &t.reglas {
        let Some(Regla::Reaccion(r)) = p.en_marcha() else { continue };
        if !toca(&r.cuando) || !r.si.iter().all(|c| c.cumple(valor)) {
            continue;
        }
        let Some(_haciendo) = Haciendo::abrir(&p.nombre) else { continue };
        let _peticion = Peticion::abrir();
        if let Err(error) = reaccionar(host, t, r, valor, sitio) {
            nucleo::anotar(format!("la regla {} falló: {error}", p.nombre));
        }
    }
}

fn reaccionar(host: &mut dyn ServerHost, t: &Todo, r: &Reaccion, valor: &Value, sitio: &Sitio) -> Result<(), String> {
    for c in &r.si {
        let Condicion::Entre { que, min, max } = c else { continue };
        match leer(host, t, que, sitio)? {
            Some((n, _)) if Condicion::entre(n, *min, *max) => {}
            _ => return Ok(()),
        }
    }
    let mut efectos = Vec::new();
    for e in &r.efectos {
        efectos.push((host.effect_key(&e.id).ok_or_else(|| format!("no existe el efecto {}", e.id))?, e));
    }
    let vivo = sitio.jugador.and_then(|j| juego::cuerpo(host, j).and_then(|c| host.living(c)));
    let valor_de = |v: &str, o: &str| t.valor_de(v, o);
    // Con precio, es un trato: o se paga todo y se da todo, o no se hace nada.
    let trato = !r.paga.is_empty();
    if trato && !efectos.is_empty() && vivo.is_none() {
        return Ok(());
    }
    let mut pagos = Vec::new();
    for (que, cuanto) in &r.paga {
        let Some(n) = cuanto.calcular(valor, &valor_de, true).filter(|n| *n >= 0) else { return Ok(()) };
        if sumar(host, t, que, sitio, -n, true)? != -n {
            return Ok(());
        }
        pagos.push((que, n));
    }
    let mut sumas = Vec::new();
    for (que, cuanto) in &r.suma {
        match cuanto.calcular(valor, &valor_de, false) {
            Some(n) if trato && sumar(host, t, que, sitio, n, true)? != n => return Ok(()),
            Some(n) => sumas.push((que, n)),
            None if trato => return Ok(()),
            None => {}
        }
    }
    let mut hechos: Vec<(&String, i64)> = Vec::new();
    let mut fallo = Ok(());
    let cambios = pagos.into_iter().map(|(que, n)| (que, -n)).chain(sumas);
    for (que, n) in cambios {
        let hecho = sumar(host, t, que, sitio, n, false);
        if let Ok(h) = hecho {
            hechos.push((que, h));
        }
        // Lo real no fue como lo ensayado: se deshace el trato entero.
        if trato && hecho != Ok(n) {
            for (q, h) in hechos.iter().rev() {
                devolver(host, t, q, sitio, -h);
            }
            return hecho.and_then(|_| Err(format!("{que} no cumplió lo ensayado")));
        }
        // Sin precio, que uno falle no quita a los demás lo suyo.
        if let Err(e) = hecho {
            fallo = Err(e);
        }
    }
    if let Some(vivo) = vivo {
        for (clave, e) in efectos {
            vivo.add_effect(host, &ActiveEffect::new(clave, e.segundos * 20, e.nivel - 1, false, true, true));
        }
    }
    fallo
}

/// Pasa lo que se pueda de un sitio a otro en lotes enteros. Devuelve los lotes.
fn convertir(host: &mut dyn ServerHost, t: &Todo, c: &Conversion, de: &Sitio, a: &Sitio) -> Result<i64, String> {
    let Some((hay, _)) = leer(host, t, &c.de, de)? else { return Ok(0) };
    let posibles = c.lotes(hay, puro::TOPE, c.lotes_por_segundo);
    if posibles == 0 || leer(host, t, &c.a, a)?.is_none() {
        return Ok(0);
    }
    let sale = -sumar(host, t, &c.de, de, -posibles * c.da.0, true)?;
    let cabe = sumar(host, t, &c.a, a, posibles * c.da.1, true)?;
    let lotes = c.lotes(sale, cabe, posibles);
    if lotes == 0 {
        return Ok(0);
    }
    let sacado = -sumar(host, t, &c.de, de, -lotes * c.da.0, false)?;
    let metido = if sacado == lotes * c.da.0 { sumar(host, t, &c.a, a, lotes * c.da.1, false) } else { Ok(0) };
    // Si lo real no fue como lo ensayado, lo que no hizo pareja vuelve a su sitio.
    let dado = *metido.as_ref().unwrap_or(&0);
    let mut hechos = dado / c.da.1;
    let sobra = dado % c.da.1;
    // Un lote a medias que ya no se puede quitar se cobra entero: nunca sale nada gratis.
    if sobra > 0 && !devolver(host, t, &c.a, a, -sobra) {
        hechos += 1;
    }
    let falta = sacado - hechos * c.da.0;
    if falta > 0 {
        devolver(host, t, &c.de, de, falta);
    }
    metido.map(|_| hechos)
}

/// Un segundo del mundo: las reglas de «cada tantos segundos», por jugador.
pub fn pulso(host: &mut dyn ServerHost) {
    if let Ok(t) = todo(host) && t.cantidades.values().any(|c| c.adaptador.is_some()) {
        adaptador::vigilar(host, &t);
        conversor::pulso(host, &t);
    }
    static PULSOS: AtomicU64 = AtomicU64::new(0);
    let pulso = PULSOS.fetch_add(1, Ordering::Relaxed) + 1;
    if !pulso.is_multiple_of(20) {
        return;
    }
    let segundo = pulso / 20;
    let Ok(t) = todo(host) else { return };
    let toca = |c: &Cuando| matches!(c, Cuando::CadaSegundos(n) if segundo.is_multiple_of(u64::from(*n)));
    if !t.reglas.iter().any(|p| matches!(p.en_marcha(), Some(Regla::Reaccion(r)) if toca(&r.cuando))) {
        return;
    }
    for jugador in host.players().server_players() {
        let Some(cuerpo) = juego::cuerpo(host, jugador) else { continue };
        if host.living(cuerpo).and_then(|v| v.alive(host)) != Some(true) {
            continue;
        }
        let sitio = Sitio { lugar: juego::donde_esta(host, jugador), jugador: Some(jugador), lado: None };
        let agachado = cuerpo.is_shift_key_down(host) == Some(true);
        hacer(host, &t, &toca, &json!({puro::AGACHADO: if agachado { "si" } else { "no" }}), &sitio);
    }
}

// ---- La puerta: lo que el puente ofrece como un mod más ----

pub fn anuncio_de_servicios() -> Vec<Value> {
    [(SERVICIO, FIRMA), (VALOR_DE, "(valor:texto,objeto:texto)->entero")]
        .map(|(n, f)| json!({"nombre": n, "firma": f, "version": [1, 0]}))
        .into()
}

pub fn datos(tipo: &str) -> Option<Vec<Value>> {
    puro::FORMAS.contains(&tipo).then(|| juego::entradas(tipo, SERVICIO))
}

/// Un mod avisa de un suceso suyo.
pub fn aviso(host: &mut dyn ServerHost, v: &Value) -> Result<(), String> {
    if v["tipo"] != puro::SUCESO {
        return Ok(());
    }
    let (origen, valor) = (v["origen"].as_str().ok_or("falta «origen»")?, &v["valor"]);
    let id = valor["suceso"].as_str().ok_or("falta «valor.suceso»")?;
    let sitio = juego::sitio(host, valor)?;
    ocurrir(host, &format!("{origen}:{id}"), valor, &sitio);
    Ok(())
}

pub fn servicio(host: &mut dyn ServerHost, nombre: &str, args: &Value) -> Result<String, String> {
    let texto = |campo: &str| args[campo].as_str().ok_or_else(|| format!("falta «{campo}»"));
    let t = todo(host)?;
    match nombre {
        SERVICIO => {
            let (que, sitio) = (texto("nombre")?, juego::sitio(host, args)?);
            match texto("op")? {
                "leer" => Ok(match leer(host, &t, que, &sitio)? {
                    Some((n, max)) => json!({"cantidad": n, "max": max}),
                    None => json!({"cantidad": null}),
                }
                .to_string()),
                "sumar" => {
                    let n = args["cantidad"].as_i64().ok_or("falta «cantidad»")?;
                    let hecho = sumar(host, &t, que, &sitio, n, args["simular"].as_bool().unwrap_or(false))?;
                    Ok(json!({"sumado": hecho}).to_string())
                }
                otra => Err(format!("no conozco la operación «{otra}»")),
            }
        }
        VALOR_DE => Ok(json!(t.valor_de(texto("valor")?, texto("objeto")?)).to_string()),
        _ => Err(format!("el puente no ofrece {nombre}")),
    }
}

// ---- Lo que se ve en el chat ----

/// Las líneas cortas para `/puente`.
/// Qué mods unen las reglas en marcha.
pub fn parejas(p: &mut Parejas) {
    let t = guardado().clone();
    let Some(t) = t else { return };
    for r in t.reglas.iter().filter_map(Puesta::en_marcha) {
        let (cantidades, suceso, valores) = r.necesita();
        let dueno = |q: &str| match t.cantidades.get(q).and_then(|c| c.adaptador.as_ref()) {
            Some(a) if !a.bloques().is_empty() => a.bloques().iter().map(|b| mod_de(b).to_owned()).collect(),
            // De un jugador: no se sabe qué mod dejó ahí ese número.
            Some(_) if q.starts_with("mio:") => Vec::new(),
            _ => vec![mod_de(q).to_owned()],
        };
        let mods: Vec<String> = cantidades.into_iter().chain(suceso).chain(valores).flat_map(dueno).collect();
        unir(p, mods.iter().map(String::as_str));
    }
}

pub fn resumen(host: &mut dyn ServerHost) -> Vec<String> {
    let Ok(t) = todo(host) else { return Vec::new() };
    let (mal, bien): (Vec<_>, Vec<_>) = t.reglas.iter().partition(|p| p.regla.is_err());
    let esperan = bien.iter().filter(|p| !p.faltan.is_empty()).count();
    vec![
        format!("Reglas: {} en marcha, {esperan} esperando a su mod, {} mal", bien.len() - esperan, mal.len() + t.fallos.len()),
        "Detalle: /puente mecanicas · /puente reglas".to_owned(),
    ]
}

/// Cómo se llama cada cosa de una regla, para enseñarla.
fn nombrar(t: &Todo, en: bool) -> impl Fn(&str, &str) -> String + '_ {
    // Lo que tiene nombre en el juego va marcado: lo traduce la pantalla, que sabe su idioma.
    move |clase: &str, n: &str| match n.split_once(':') {
        Some(("fluido" | "objeto", _)) if clase.is_empty() => format!("⟦{n}⟧"),
        _ if clase.is_empty() => {
            let otro = t.sucesos.get(n).or_else(|| t.valores.get(n).map(|(titulo, _)| titulo));
            decir(en, &otro.cloned().unwrap_or_else(|| t.titulo(n)))
        }
        _ if matches!(clase, "efecto" | "objeto" | "bloque" | "criatura") && !n.contains('*') => format!("⟦{clase}:{n}⟧"),
        _ => n.to_owned(),
    }
}

/// Lo que JEI enseña de las conexiones: las reglas en marcha y cuánto vale cada objeto.
pub fn para_pantalla(host: &mut dyn ServerHost, en: bool) -> Result<String, String> {
    /// Más no caben cómodamente en la pantalla ni en la red.
    const OBJETOS: usize = 5000;
    let t = todo(host)?;
    let titulo = nombrar(&t, en);
    let reglas: Vec<Value> = t
        .reglas
        .iter()
        .filter_map(|p| Some((&p.nombre, p.en_marcha()?)))
        .map(|(nombre, r)| {
            let [entra, sale] = r.cosas().map(|v| v.into_iter().map(|(clase, id, n)| json!([clase, id, n])).collect::<Vec<_>>());
            json!({"id": nombre, "texto": r.explicar_con(en, &titulo), "entra": entra, "sale": sale})
        })
        .collect();
    let mut quedan = OBJETOS;
    let valores: Vec<Value> = t
        .valores
        .iter()
        .map(|(nombre, (titulo, tabla))| {
            let tabla: BTreeMap<&String, &i64> = tabla.iter().take(quedan).collect();
            quedan -= tabla.len();
            json!({"id": nombre, "titulo": titulo, "tabla": tabla})
        })
        .collect();
    Ok(json!({"en": en, "reglas": reglas, "valores": valores}).to_string())
}

pub fn mecanicas(host: &mut dyn ServerHost) -> Vec<String> {
    let t = match todo(host) {
        Ok(t) => t,
        Err(e) => return vec![e],
    };
    let linea = |n: &String, titulo: &str| format!(" {n} ({titulo})");
    let de = |jugador: bool| t.cantidades.iter().filter(move |(_, c)| (c.donde == Donde::Jugador) == jugador).map(|(n, c)| linea(n, &c.titulo));
    let mut lineas = vec!["Del jugador:".to_owned()];
    lineas.extend(de(true));
    lineas.push("De bloques y lugares:".to_owned());
    lineas.extend(de(false));
    lineas.push(" fluido:<id> y objeto:<id> (en tanques y cofres)".to_owned());
    lineas.push("Sucesos:".to_owned());
    lineas.extend(t.sucesos.iter().map(|(n, titulo)| linea(n, titulo)));
    if !t.valores.is_empty() {
        lineas.push("Valores de objetos:".to_owned());
        lineas.extend(t.valores.iter().map(|(n, (titulo, tabla))| format!(" {n} ({titulo}): {} objetos", tabla.len())));
    }
    lineas
}

pub fn reglas(host: &mut dyn ServerHost, en: bool) -> Vec<String> {
    lineas_de_reglas(host, en, false)
}

fn lineas_de_reglas(host: &mut dyn ServerHost, en: bool, solo_mias: bool) -> Vec<String> {
    const TOPE: usize = 30;
    let t = match todo(host) {
        Ok(t) => t,
        Err(e) => return vec![e],
    };
    let mut lineas: Vec<String> = t.fallos.iter().map(|f| format!("Mal: {f}")).collect();
    let puestas: Vec<&Puesta> = t.reglas.iter().filter(|p| p.mia.is_some() || !solo_mias).collect();
    lineas.extend(puestas.iter().take(TOPE).map(|p| {
        let quien = p.mia.map_or_else(|| p.nombre.clone(), |n| format!("Tuya {n}"));
        match &p.regla {
            Err(e) => format!("Mal: {quien}: {e}"),
            Ok(r) if p.faltan.is_empty() => format!("Sí: {quien}: {}", r.explicar(en)),
            Ok(_) => format!("Espera: {quien}: falta {}", p.faltan.join(", ")),
        }
    }));
    if puestas.len() > TOPE {
        lineas.push(format!("… y {} más", puestas.len() - TOPE));
    }
    if puestas.is_empty() {
        lineas.push("No hay reglas. Ejemplo: /puente une puente:matar puente:comida 1".to_owned());
    }
    lineas
}

/// Cambia el archivo del usuario; las reglas se vuelven a leer.
fn cambiar_reglas(host: &mut dyn ServerHost, cambio: impl FnOnce(Option<&str>) -> Result<String, String>) -> Result<(), String> {
    let archivo = archivo_del_usuario(host);
    let nuevo = cambio(texto_del_usuario(host)?.as_deref())?;
    escribir_texto(&archivo, &nuevo)?;
    // La guardia de los adaptadores sigue como estaba: solo cambiaron las reglas.
    *guardado() = None;
    Ok(())
}

/// Cambia el archivo del usuario y cuenta cómo quedó.
pub fn editar(host: &mut dyn ServerHost, en: bool, cambio: impl FnOnce(Option<&str>) -> Result<String, String>) -> Vec<String> {
    if let Err(e) = cambiar_reglas(host, cambio) {
        return vec![e];
    }
    let mut lineas = lineas_de_reglas(host, en, true);
    lineas.push("Guardado en sunrise-mods/puente-reglas.json".to_owned());
    lineas
}
