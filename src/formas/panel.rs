//! La pantalla del conversor, por el lado del servidor: qué se ve a cada lado, qué cambia, y las
//! órdenes que llegan de ella. Todo se vuelve a comprobar aquí: la pantalla solo pide.
use super::{Sitio, Todo, conversor, juego, leer, precio, puro, puro::{Donde, Regla}, sumar, todo};
use crate::idioma::{de_jugador, decir};
use crate::jei::textos::trocear;
use mod_api::{GameMode, LevelRef, PayloadId, PlayerRef, Registrar, ServerHost, ToClient, ToServer, Wire};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock};

/// Más no se ven cómodos en un teléfono.
const CANDIDATOS: usize = 60;
/// Sugerencias a la vez, y por cada cosa de detrás.
const SUGERENCIAS: usize = 6;
const POR_COSA: usize = 3;
/// Lo más de un líquido que se propone mover de una vez: un cubo.
const CUBO: i64 = 1000;
/// Como en un cofre: más lejos no se toca.
const ALCANCE: f64 = 8.0;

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
    // Opcional: quien tenga un puente más viejo entra igual y lo lee en el chat.
    let mut canal = canales.registrar("1").optional();
    let vista = canal.play_to_client_typed::<Vista>(PayloadId("puente:conversor".to_owned()), |vista, cx| {
        let host = cx.client_host().map_err(|e| format!("{e:?}"))?;
        crate::menu::conversor::llegar(host, &vista.textos.concat());
        Ok(())
    });
    let orden = canal.play_to_server_typed::<Orden>(PayloadId("puente:conversor_orden".to_owned()), |orden, cx| {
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

/// Por qué se manda la pantalla.
struct Motivo {
    abre: bool,
    /// Respuesta a «crea»: si salió bien.
    creada: Option<bool>,
}

pub fn permiso(host: &dyn ServerHost, jugador: PlayerRef) -> bool {
    // El mismo que pide `/puente convierte`.
    jugador.permission_level(host).is_some_and(|n| n >= 2)
}

/// Manda la pantalla; `false` si ese jugador no la tiene.
pub fn abrir(host: &mut dyn ServerHost, jugador: PlayerRef, nivel: LevelRef, pos: [i32; 3]) -> bool {
    enviar(host, jugador, nivel, pos, Motivo { abre: true, creada: None }, "")
}

fn enviar(host: &mut dyn ServerHost, jugador: PlayerRef, nivel: LevelRef, pos: [i32; 3], motivo: Motivo, aviso: &str) -> bool {
    let (Some(envio), Some((de, a))) = (VISTA.get(), conversor::lados(host, nivel, pos)) else { return false };
    let en = de_jugador(jugador.uuid());
    let mut v = match todo(host) {
        Ok(t) => vista(host, &t, en, jugador, (nivel, pos), &de, &a),
        Err(e) => json!({"error": decir(en, &e)}),
    };
    v["pos"] = json!(pos);
    v["abre"] = json!(motivo.abre);
    v["creada"] = json!(motivo.creada);
    v["aviso"] = json!(decir(en, aviso));
    let textos = trocear(&v.to_string()).into_iter().map(str::to_owned).collect();
    envio.send(host, jugador, &Vista { textos }).is_ok()
}

fn vista(host: &mut dyn ServerHost, t: &Todo, en: bool, jugador: PlayerRef, (nivel, pos): (LevelRef, [i32; 3]), de: &Sitio, a: &Sitio) -> Value {
    let apagadas = conversor::apagadas(host, nivel, pos);
    let mut reglas = Vec::new();
    for p in &t.reglas {
        let Some(Regla::Conversion(c)) = p.en_marcha() else { continue };
        let (Ok(Some((hay, _))), Ok(Some((tiene, max)))) = (leer(host, t, &c.de, de), leer(host, t, &c.a, a)) else { continue };
        let clave = c.clave();
        let si = !apagadas.contains(&clave);
        let estado = if !si {
            "apagada"
        } else if hay < c.da.0 {
            "falta"
        } else if sumar(host, t, &c.a, a, c.da.1, true).unwrap_or(0) < c.da.1 {
            "lleno"
        } else {
            "va"
        };
        reglas.push(json!({
            "clave": clave, "de": cosa(t, en, &c.de), "a": cosa(t, en, &c.a), "da": [c.da.0, c.da.1],
            "hay": hay, "tiene": tiene, "max": max, "estado": estado, "mia": p.mia,
        }));
    }
    let edita = permiso(host, jugador);
    let mut v = json!({"reglas": reglas, "edita": edita});
    if edita {
        let objetos = valores(t);
        let puestas = || t.reglas.iter().filter_map(super::Puesta::en_marcha);
        let precios = precio::por_reglas(puestas(), &objetos);
        let mut lado = |sitio, lleva| candidatos(host, t, sitio, lleva, &|id, max| precio::valor(id, max, &objetos, &precios));
        let (dan, reciben) = (lado(de, None), lado(a, Some(jugador)));
        let ver = |cosas: &[(precio::Cosa, Option<i64>)], da: bool| -> Vec<Value> {
            let uno = |(c, max): &(precio::Cosa, Option<i64>)| {
                let vale = c.valor.map(|v| if da { v.da } else { v.recibe });
                json!([cosa(t, en, &c.id), c.hay, max, vale, c.tope, c.valor.is_some_and(|v| v.aprox)])
            };
            cosas.iter().map(uno).collect()
        };
        v["dan"] = json!(ver(&dan, true));
        v["reciben"] = json!(ver(&reciben, false));
        let (dan, reciben): (Vec<_>, Vec<_>) = (dan.into_iter().map(|c| c.0).collect(), reciben.into_iter().map(|c| c.0).collect());
        let cabe = precio::Cabe::con(puestas());
        let mut probadas: BTreeMap<(String, bool), bool> = BTreeMap::new();
        let mut salen: Vec<precio::Sugerencia> = Vec::new();
        for s in precio::sugerir(&dan, &reciben) {
            if salen.len() == SUGERENCIAS {
                break;
            }
            if salen.iter().filter(|x| x.de == s.de).count() == POR_COSA || !cabe.cabe(&s) {
                continue;
            }
            // Que de verdad se deje sacar y meter; lleno no cuenta como que no. Solo se prueba con lo
            // del juego, y una vez cada cosa: a otro mod no se le pide nada por mirar.
            let mut prueba = |id: &str, sitio: &Sitio, n: i64| {
                let clave = (id.to_owned(), n < 0);
                *probadas.entry(clave).or_insert_with(|| !juego::es_del_juego(id) || sumar(host, t, id, sitio, n, true).is_ok_and(|m| m != 0))
            };
            if prueba(&s.de, de, -1) && (reciben.iter().any(|c| c.id == s.a && c.hay > 0) || prueba(&s.a, a, 1)) {
                salen.push(s);
            }
        }
        v["sugiere"] = salen.iter().map(|s| json!({"de": cosa(t, en, &s.de), "a": cosa(t, en, &s.a), "da": s.da, "aprox": s.aprox})).collect();
    }
    v
}

/// Lo que vale cada objeto, según las recetas. Se calcula una vez por cada recarga.
fn valores(t: &Todo) -> Arc<precio::Tabla> {
    static HECHOS: Mutex<Option<(u64, Arc<precio::Tabla>)>> = Mutex::new(None);
    let mut hechos = HECHOS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, v)) = hechos.as_ref().filter(|(g, _)| *g == t.generacion) {
        return v.clone();
    }
    let empieza = std::time::Instant::now();
    let procesos = crate::auto::procesos();
    let v = Arc::new(precio::tabla(&crate::auto::recetas_que_se_entienden(), &crate::auto::crudos(), &crate::auto::minerales(), &procesos));
    log::info!("puente: precios con {} recetas, en {} ms", procesos.len(), empieza.elapsed().as_millis());
    *hechos = Some((t.generacion, v.clone()));
    v
}

/// (id, título). Lo que tiene nombre en el juego va marcado: lo traduce la pantalla.
pub(super) fn cosa(t: &Todo, en: bool, id: &str) -> Value {
    let del_juego = id.starts_with("fluido:") || id.starts_with("objeto:");
    json!([id, if del_juego { format!("⟦{id}⟧") } else { decir(en, &t.titulo(id)) }])
}

/// Lo que ese bloque tiene (o, para recibir, también lo que podría guardar de lo que lleva el jugador).
fn candidatos(
    host: &mut dyn ServerHost,
    t: &Todo,
    sitio: &Sitio,
    lleva: Option<PlayerRef>,
    valor: &dyn Fn(&str, Option<i64>) -> Option<precio::Valor>,
) -> Vec<(precio::Cosa, Option<i64>)> {
    let mut ids: Vec<String> = t.cantidades.iter().filter(|(_, c)| c.donde == Donde::Lugar).map(|(n, _)| n.clone()).collect();
    ids.extend(juego::contenido(host, sitio));
    if let Some(jugador) = lleva {
        ids.extend(juego::lo_que_lleva(host, jugador));
    }
    let mut vistos = BTreeSet::new();
    let mut salen = Vec::new();
    for id in ids {
        if salen.len() == CANDIDATOS {
            break;
        }
        if vistos.insert(id.clone())
            && let Ok(Some((hay, max))) = leer(host, t, &id, sitio)
        {
            let tope = if let Some(o) = id.strip_prefix("objeto:") {
                juego::monton(host, o)
            } else if id.starts_with("fluido:") {
                CUBO
            } else {
                max.unwrap_or(CUBO)
            };
            // Lo que no se amontona es una herramienta o algo único: no se le pone precio.
            let arde = id.strip_prefix("objeto:").map_or(0, |o| juego::arde(host, o));
            let valor = valor(&id, max).filter(|_| tope > 1).map(|v| v.con_fuego(arde));
            salen.push((precio::Cosa { id, hay, valor, tope }, max));
        }
    }
    salen
}

fn atender(host: &mut dyn ServerHost, jugador: PlayerRef, v: &Value) {
    let pos: Option<[i32; 3]> = serde_json::from_value(v["pos"].clone()).ok();
    let Some(cuerpo) = juego::cuerpo(host, jugador) else { return };
    let (Some(pos), Some(nivel), Some(yo)) = (pos, cuerpo.level(host), cuerpo.position(host)) else { return };
    let lejos: f64 = (0..3).map(|i| (yo[i] - f64::from(pos[i]) - 0.5).powi(2)).sum();
    // `lados` comprueba que ahí haya un conversor cargado.
    // Quien solo mira no toca nada.
    if jugador.game_mode(host).is_none_or(|m| m == GameMode::Spectator) {
        return;
    }
    if lejos > ALCANCE * ALCANCE || conversor::lados(host, nivel, pos).is_none() {
        return;
    }
    let hecho = match v["op"].as_str() {
        Some("pon") => v["clave"].as_str().map_or(Ok(""), |clave| poner(host, nivel, pos, clave, v["si"] == true).map(|()| "")),
        Some("crea") => con_permiso(host, jugador, |host| crear(host, v)).map(|()| "Hecho: vale para todos los conversores"),
        Some("quita") => con_permiso(host, jugador, |host| quitar(host, v)).map(|()| "Quitada"),
        _ => Ok(""),
    };
    let creada = (v["op"] == "crea").then_some(hecho.is_ok());
    let aviso = hecho.map_or_else(|e| e, str::to_owned);
    enviar(host, jugador, nivel, pos, Motivo { abre: false, creada }, &aviso);
}

pub fn con_permiso(host: &mut dyn ServerHost, jugador: PlayerRef, hace: impl FnOnce(&mut dyn ServerHost) -> Result<(), String>) -> Result<(), String> {
    if permiso(host, jugador) { hace(host) } else { Err("Para eso hace falta tener los trucos activados".to_owned()) }
}

fn poner(host: &mut dyn ServerHost, nivel: LevelRef, pos: [i32; 3], clave: &str, si: bool) -> Result<(), String> {
    // Solo reglas que existen: lo guardado no puede crecer sin fin.
    let t = todo(host)?;
    let claves: BTreeSet<String> = t.reglas.iter().filter_map(|p| p.regla.as_ref().ok()?.conversion().map(puro::Conversion::clave)).collect();
    if claves.contains(clave) {
        conversor::cambiar_apagadas(host, nivel, pos, |apagadas| {
            apagadas.retain(|c| claves.contains(c));
            if si { apagadas.remove(clave); } else { apagadas.insert(clave.to_owned()); }
        })?;
    }
    Ok(())
}

/// La regla que lleva ese número en el archivo del usuario.
fn mia(t: &Todo, n: usize) -> Option<&super::Puesta> {
    t.reglas.iter().find(|p| p.mia == Some(n))
}

fn crear(host: &mut dyn ServerHost, v: &Value) -> Result<(), String> {
    let texto = |c: &str| v[c].as_str().unwrap_or_default().to_owned();
    let (gasta, da) = (v["da"][0].as_i64().unwrap_or(0), v["da"][1].as_i64().unwrap_or(0));
    crear_regla(host, puro::escribir_convierte(&format!("{} {} {gasta} {da}", texto("de"), texto("a")))?)
}

/// Añade una regla al archivo del usuario, si cabe con las demás y sirve.
pub fn crear_regla(host: &mut dyn ServerHost, regla: Value) -> Result<(), String> {
    let nueva = puro::leer_regla(&regla)?;
    puro::cabe_con(todo(host)?.reglas.iter().filter_map(super::Puesta::en_marcha), &nueva).map_err(en_corto)?;
    let mut n = 0;
    super::cambiar_reglas(host, |archivo| {
        let nuevo = puro::anadir(archivo, regla)?;
        n = puro::leer_archivo(&nuevo)?.0.len();
        Ok(nuevo)
    })?;
    let t = todo(host)?;
    let fallo = match mia(&t, n) {
        Some(p) => p.regla.as_ref().err().cloned(),
        None => Some("esa regla está apagada en tus archivos".to_owned()),
    };
    match fallo {
        None => Ok(()),
        // Una regla que no sirve no se queda en el archivo.
        Some(e) => super::cambiar_reglas(host, |archivo| puro::quitar(archivo, n)).and(Err(en_corto(e))),
    }
}

/// La pantalla solo tiene una línea para decirlo.
pub fn en_corto(e: String) -> String {
    if e.starts_with(puro::VUELTA) { "No se puede: ir y volver daría cosas gratis".to_owned() } else { e }
}

fn quitar(host: &mut dyn ServerHost, v: &Value) -> Result<(), String> {
    let n = v["mia"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
    // Si el archivo cambió mientras tanto, ese número ya puede ser otra regla.
    let t = todo(host)?;
    let misma = mia(&t, n).and_then(|p| p.regla.as_ref().ok()?.conversion()).is_some_and(|c| v["clave"] == c.clave());
    if !misma {
        return Err("Esa regla ya no está".to_owned());
    }
    super::cambiar_reglas(host, |archivo| puro::quitar(archivo, n))
}
