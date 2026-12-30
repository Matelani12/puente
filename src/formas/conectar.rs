//! La pantalla de conectar datos, por el lado del servidor: los números que guarda el bloque que se
//! mira y los que los mods dejan en el jugador, cuáles cambiaron al usar la cosa, y darles nombre
//! para que el puente los use. Todo se vuelve a comprobar aquí: la pantalla solo pide.
use super::mirar::{cambiar, mirado, ya_es};
use super::panel::{con_permiso, permiso};
use super::puro::{self, Numero, Origen};
use super::{Sitio, Todo, adaptador, leer, leer_texto, mirar, todo};
use crate::idioma::{de_jugador, decir};
use crate::jei::textos::trocear;
use mod_api::{GameMode, PayloadId, PlayerRef, Registrar, ServerHost, ToClient, ToServer, Wire};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// Más no se ven cómodos en un teléfono.
const DATOS: usize = 80;
/// Lo que se recuerda de cada jugador para decir qué cambió.
const RECUERDOS: usize = 2000;
/// Lo que suelen llevar los mods, para no tener que escribir.
const NOMBRES: [&str; 13] = ["Maná", "Energía", "Calor", "Frío", "Agua", "Combustible", "Presión", "Progreso", "Carga", "Sed", "Cansancio", "Potencia", "Puntos"];

#[derive(Clone, Debug, PartialEq, Eq, Wire)]
pub struct Vista {
    pub textos: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Wire)]
pub struct Orden {
    pub texto: String,
}

static VISTA: OnceLock<ToClient<Vista>> = OnceLock::new();
pub static ORDEN: OnceLock<ToServer<Orden>> = OnceLock::new();

pub fn registrar(r: &mut dyn Registrar) {
    let mut canales = r.payload_handlers();
    let mut canal = canales.registrar("1").optional();
    let vista = canal.play_to_client_typed::<Vista>(PayloadId("puente:conectar".to_owned()), |vista, cx| {
        let host = cx.client_host().map_err(|e| format!("{e:?}"))?;
        crate::menu::conectar::llegar(host, &vista.textos.concat());
        Ok(())
    });
    let orden = canal.play_to_server_typed::<Orden>(PayloadId("puente:conectar_orden".to_owned()), |orden, cx| {
        let jugador = cx.player().map_err(|e| format!("{e:?}"))?;
        let host = cx.server_host().map_err(|e| format!("{e:?}"))?;
        // Una orden rara no echa a nadie: se deja pasar.
        if let Ok(v) = serde_json::from_str::<Value>(&orden.texto) {
            atender(host, jugador, &v);
        }
        Ok(())
    });
    let _ = VISTA.set(vista);
    let _ = ORDEN.set(orden);
}

/// Dueño y dato → lo que valía.
type Valores = BTreeMap<(String, String), f64>;

#[derive(Default)]
struct Memoria {
    /// Lo último que se vio con la pantalla abierta.
    ultimo: Valores,
    /// Lo que había la vez anterior: con esto se compara mientras está abierta.
    antes: Valores,
    /// Los que ya habían cambiado al abrirla. Solo estos suben: una fila no se mueve bajo el dedo.
    primero: BTreeSet<(String, String)>,
}

static MEMORIA: Mutex<BTreeMap<u128, Memoria>> = Mutex::new(BTreeMap::new());

fn memoria() -> MutexGuard<'static, BTreeMap<u128, Memoria>> {
    MEMORIA.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn olvidar() {
    memoria().clear();
}

/// Manda la pantalla; `false` si ese jugador no la tiene.
pub fn abrir(host: &mut dyn ServerHost, jugador: PlayerRef) -> bool {
    enviar(host, jugador, true, None, "")
}

/// `creada`: respuesta a «crea», si salió bien.
fn enviar(host: &mut dyn ServerHost, jugador: PlayerRef, abre: bool, creada: Option<bool>, aviso: &str) -> bool {
    let Some(envio) = VISTA.get() else { return false };
    let en = de_jugador(jugador.uuid());
    let mut v = match todo(host) {
        Err(e) => json!({"error": decir(en, &e)}),
        // Como `/data`: ver lo que guardan las cosas pide permiso de trucos.
        Ok(_) if !permiso(host, jugador) => json!({"error": decir(en, "Para eso hace falta tener los trucos activados")}),
        Ok(t) => vista(host, &t, en, jugador, abre),
    };
    v["abre"] = json!(abre);
    v["creada"] = json!(creada);
    v["aviso"] = json!(decir(en, aviso));
    let textos = trocear(&v.to_string()).into_iter().map(str::to_owned).collect();
    envio.send(host, jugador, &Vista { textos }).is_ok()
}

/// Los números de un dueño: qué clase es, para la orden que vuelva, y cómo recordarlos.
struct Grupo {
    clase: &'static str,
    origen: Origen,
    recuerdo: String,
    numeros: BTreeMap<String, Numero>,
}

impl Grupo {
    fn origen_apagado(&self) -> bool {
        matches!(&self.origen, Origen::Bloques(b) if b.iter().any(|b| crate::nucleo::mod_apagado(crate::menu::puro::mod_de(b))))
    }
}

fn grupos(host: &mut dyn ServerHost, jugador: PlayerRef) -> (Vec<Grupo>, Value, Sitio) {
    let mut sale = Vec::new();
    let (mut bloque, mut sitio) = (Value::Null, Sitio { jugador: Some(jugador), ..Sitio::default() });
    if let Some((nivel, pos, id)) = mirar::apuntado(host, jugador) {
        bloque = json!([id, format!("⟦bloque:{id}⟧")]);
        sitio.lugar = Some((nivel, pos));
        if let Ok(m) = mirado(host, jugador) {
            let recuerdo = format!("{id} {} {pos:?}", super::juego::dimension(host, nivel));
            sale.push(Grupo { clase: "bloque", origen: m.origen(), recuerdo, numeros: m.numeros });
        }
    }
    let mut suyo = |clase: &'static str, origen, numeros| sale.push(Grupo { clase, origen, recuerdo: clase.to_owned(), numeros });
    suyo("jugador", Origen::Jugador, adaptador::sueltos(host, jugador));
    suyo("marcador", Origen::Marcador, adaptador::marcadores(host, jugador));
    (sale, bloque, sitio)
}

/// `12`, `0.5`, `3.14`
fn corto(n: f64) -> String {
    let t = format!("{n:.2}");
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn vista(host: &mut dyn ServerHost, t: &Todo, en: bool, jugador: PlayerRef, abre: bool) -> Value {
    let (grupos, bloque, sitio) = grupos(host, jugador);
    let mut todas = memoria();
    let m = todas.entry(jugador.uuid()).or_default();
    if m.ultimo.len() + m.antes.len() > RECUERDOS {
        // Se olvida lo de otros bloques; lo que se está mirando, no.
        let sigue = |c: &(String, String)| grupos.iter().any(|g| g.recuerdo == c.0);
        m.ultimo.retain(|c, _| sigue(c));
        m.antes.retain(|c, _| sigue(c));
    }
    if abre {
        m.antes = m.ultimo.clone();
        m.primero.clear();
    }
    let mut filas = Vec::new();
    for g in &grupos {
        let del_bloque = g.clase == "bloque";
        for (dato, n) in &g.numeros {
            let clave = (g.recuerdo.clone(), dato.clone());
            let antes = *m.antes.entry(clave.clone()).or_insert(n.valor);
            if abre && antes != n.valor {
                m.primero.insert(clave.clone());
            }
            let sube = m.primero.contains(&clave);
            m.ultimo.insert(clave, n.valor);
            let ya = ya_es(t, &g.origen, dato).map(|q| decir(en, &t.titulo(q)));
            let fila = json!({
                "de": g.clase, "dato": dato, "nombre": puro::titulo_del_dato(dato), "vale": corto(n.valor),
                "antes": (antes != n.valor).then(|| corto(antes)), "ya": ya,
                "max": puro::maximo_del_dato(dato, &g.numeros), "hay": n.valor.ceil() as i64,
            });
            filas.push(((!del_bloque, !sube), fila));
        }
    }
    drop(todas);
    filas.sort_by_key(|(orden, _)| *orden);
    let (del_bloque, suyos): (Vec<_>, Vec<_>) = filas.into_iter().partition(|((suyo, _), _)| !suyo);
    let datos: Vec<Value> = del_bloque.into_iter().take(DATOS).chain(suyos.into_iter().take(DATOS)).map(|(_, f)| f).collect();
    let (mios, error) = match leer_texto(&mirar::archivo(host)).and_then(|t| puro::adaptadores_del_usuario(t.as_deref())) {
        Ok(mios) => (mios, None),
        Err(e) => (Default::default(), Some(decir(en, &e))),
    };
    let mut puestos = Vec::new();
    for (nombre, v) in &mios {
        let hay = leer(host, t, nombre, &sitio).ok().flatten().map(|(n, _)| n);
        let de = v["bloques"][0].as_str().map(|b| format!("⟦bloque:{b}⟧"));
        puestos.push(json!({"nombre": nombre, "titulo": decir(en, v["nombre"].as_str().unwrap_or(nombre)), "dato": v["dato"], "de": de, "hay": hay}));
    }
    let nombres: Vec<Value> = NOMBRES.iter().map(|n| json!([n, decir(en, n)])).collect();
    json!({"bloque": bloque, "datos": datos, "mios": puestos, "nombres": nombres, "mal": error})
}

fn atender(host: &mut dyn ServerHost, jugador: PlayerRef, v: &Value) {
    // Quien solo mira no toca nada.
    let mira = jugador.game_mode(host).is_none_or(|m| m == GameMode::Spectator);
    let hecho = match v["op"].as_str() {
        Some("crea" | "quita") if mira => Err("Como espectador solo puedes mirar".to_owned()),
        Some("crea") => con_permiso(host, jugador, |host| crear(host, jugador, v)).map(|()| match v["de"].as_str() {
            Some("bloque") => "Hecho: ya sale en el conversor",
            _ => "Hecho: ya sale en las mecánicas del jugador",
        }),
        Some("quita") => {
            let quitar = |host: &mut dyn ServerHost| {
                let nombre = v["nombre"].as_str().unwrap_or_default();
                cambiar(host, |t| puro::sin_adaptador(t, nombre))
            };
            con_permiso(host, jugador, quitar).map(|()| "Quitado")
        }
        _ => Ok(""),
    };
    let creada = (v["op"] == "crea").then_some(hecho.is_ok());
    let aviso = hecho.map_or_else(|e| e, str::to_owned);
    enviar(host, jugador, v["op"] == "abre", creada, &aviso);
}

fn crear(host: &mut dyn ServerHost, jugador: PlayerRef, v: &Value) -> Result<(), String> {
    let (dato, titulo) = (v["dato"].as_str().unwrap_or_default(), v["nombre"].as_str().unwrap_or_default());
    let max = match &v["max"] {
        Value::Null => None,
        n => Some(n.as_i64().filter(|m| (1..=puro::TOPE).contains(m)).ok_or_else(|| format!("«{n}» no vale como máximo"))?),
    };
    let (grupos, bloque, _) = grupos(host, jugador);
    let mismo = v["de"] != "bloque" || v["bloque"] == bloque[0];
    let g = grupos.iter().find(|g| v["de"] == g.clase && mismo && g.numeros.contains_key(dato)).ok_or("Ese dato ya no está: mira otra vez la cosa")?;
    // Con su mod apagado no se leería, y cada intento dejaría otro en el archivo.
    if g.origen_apagado() {
        return Err("Ese mod está apagado en el menú del puente".to_owned());
    }
    if let Some(q) = ya_es(&*todo(host)?, &g.origen, dato) {
        return Err(format!("ese dato ya es {q}: usa ese nombre"));
    }
    cambiar(host, |t| {
        let (nombre, titulo) = puro::nombre_libre(t, titulo)?;
        puro::con_adaptador(t, &nombre, Some(&titulo), &g.origen, dato, max)
    })
}
