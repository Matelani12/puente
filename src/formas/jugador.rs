//! La pantalla de las mecánicas del jugador, por el lado del servidor: lo que lleva cada uno (maná,
//! sed, vida…), las reglas que lo cambian y las órdenes que llegan de ella. Todo se vuelve a
//! comprobar aquí: la pantalla solo pide.
use super::{Puesta, Sitio, Todo, juego, leer, nombrar, puro, puro::{Donde, Regla}, todo};
use super::panel::{con_permiso, cosa, crear_regla, permiso};
use crate::idioma::{de_jugador, decir};
use crate::jei::textos::trocear;
use mod_api::{EffectCategory, GameMode, PayloadId, PlayerRef, Registrar, ServerHost, ToClient, ToServer, Wire};
use serde_json::{Value, json};
use std::ops::ControlFlow;
use std::sync::OnceLock;

/// Más no se ven cómodas en un teléfono.
const COSAS: usize = 60;
const EFECTOS: usize = 150;
const REGLAS: usize = 100;
/// Hacen todo de golpe en cada instante: con segundos no tienen sentido.
const DE_GOLPE: [&str; 3] = ["minecraft:instant_health", "minecraft:instant_damage", "minecraft:saturation"];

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
    let vista = canal.play_to_client_typed::<Vista>(PayloadId("puente:jugador".to_owned()), |vista, cx| {
        let host = cx.client_host().map_err(|e| format!("{e:?}"))?;
        crate::menu::jugador::llegar(host, &vista.textos.concat());
        Ok(())
    });
    let orden = canal.play_to_server_typed::<Orden>(PayloadId("puente:jugador_orden".to_owned()), |orden, cx| {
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

/// Manda la pantalla; `false` si ese jugador no la tiene.
pub fn abrir(host: &mut dyn ServerHost, jugador: PlayerRef) -> bool {
    enviar(host, jugador, true, None, "")
}

/// `creada`: respuesta a «crea», si salió bien.
fn enviar(host: &mut dyn ServerHost, jugador: PlayerRef, abre: bool, creada: Option<bool>, aviso: &str) -> bool {
    let Some(envio) = VISTA.get() else { return false };
    let en = de_jugador(jugador.uuid());
    let mut v = match todo(host) {
        Ok(t) => vista(host, &t, en, jugador),
        Err(e) => json!({"error": decir(en, &e)}),
    };
    v["en"] = json!(en);
    v["abre"] = json!(abre);
    v["creada"] = json!(creada);
    v["aviso"] = json!(decir(en, aviso));
    let textos = trocear(&v.to_string()).into_iter().map(str::to_owned).collect();
    envio.send(host, jugador, &Vista { textos }).is_ok()
}

/// Para reconocer una regla aunque su número cambie.
fn clave(r: &Regla) -> String {
    r.explicar(false)
}

/// Las del jugador, estén como estén; la segunda parte, si está encendida.
fn reacciones(t: &Todo) -> impl Iterator<Item = (&Puesta, &Regla, bool)> {
    let todas = t.reglas.iter().map(|p| (p, true)).chain(t.apagadas.iter().map(|p| (p, false)));
    todas.filter_map(|(p, si)| Some((p, p.regla.as_ref().ok().filter(|r| r.conversion().is_none())?, si)))
}

fn vista(host: &mut dyn ServerHost, t: &Todo, en: bool, jugador: PlayerRef) -> Value {
    let sitio = Sitio { lugar: juego::donde_esta(host, jugador), jugador: Some(jugador), lado: None };
    // Primero lo que lleva encima; luego lo del sitio donde está (temperatura…), si ahí hay.
    let mut nombres: Vec<(&String, bool)> = t.cantidades.iter().map(|(n, c)| (n, c.donde != Donde::Jugador)).collect();
    nombres.sort_by_key(|(_, lugar)| *lugar);
    let mut cosas = Vec::new();
    for (n, _) in nombres {
        if cosas.len() == COSAS {
            break;
        }
        if let Ok(Some((hay, max))) = leer(host, t, n, &sitio) {
            cosas.push(json!([cosa(t, en, n), hay, max]));
        }
    }
    let mut reglas: Vec<(bool, Value)> = {
        let nombre = nombrar(t, en);
        // Una regla de otro mod que espera a un tercero no dice nada aquí; la del usuario sí.
        reacciones(t)
            .filter(|(p, ..)| p.mia.is_some() || p.faltan.is_empty())
            .map(|(p, r, si)| {
                let v = json!({
                    "id": p.nombre, "clave": clave(r), "texto": r.explicar_con(en, &nombre),
                    "si": si, "mia": p.mia.is_some(), "falta": p.faltan.join(", "),
                });
                (p.mia.is_none(), v)
            })
            .collect()
    };
    reglas.sort_by_key(|(ajena, _)| *ajena);
    let reglas: Vec<Value> = reglas.into_iter().take(REGLAS).map(|(_, v)| v).collect();
    let edita = permiso(host, jugador);
    let mut v = json!({"cosas": cosas, "reglas": reglas, "edita": edita});
    if edita {
        v["sucesos"] = t.sucesos.iter().map(|(n, titulo)| json!([n, decir(en, titulo)])).collect();
        v["efectos"] = efectos(host).iter().map(|e| json!([format!("efecto:{e}"), format!("⟦efecto:{e}⟧")])).collect();
    }
    v
}

/// Los efectos del juego y de los mods; los buenos primero.
fn efectos(host: &dyn ServerHost) -> Vec<String> {
    let mut ids = Vec::new();
    let _ = host.visit_registry_entries("minecraft:mob_effect", &mut |id| {
        ids.push(id.to_owned());
        ControlFlow::Continue(())
    });
    ids.retain(|id| !DE_GOLPE.contains(&id.as_str()) && host.effect_key(id).is_some());
    ids.sort_by_key(|id| host.effect_key(id).and_then(|k| k.category(host)) != Some(EffectCategory::Beneficial));
    ids.truncate(EFECTOS);
    ids
}

fn atender(host: &mut dyn ServerHost, jugador: PlayerRef, v: &Value) {
    // Quien solo mira no toca nada.
    let mira = jugador.game_mode(host).is_none_or(|m| m == GameMode::Spectator);
    let hecho = match v["op"].as_str() {
        Some("pon" | "crea" | "quita") if mira => Err("Como espectador solo puedes mirar".to_owned()),
        Some("pon") => con_permiso(host, jugador, |host| poner(host, v)).map(|()| ""),
        Some("crea") => {
            let crear = |host: &mut dyn ServerHost| puro::escribir_jugador(&v["regla"]).and_then(|r| crear_regla(host, r));
            con_permiso(host, jugador, crear).map(|()| "Hecho: vale para todos los jugadores")
        }
        Some("quita") => con_permiso(host, jugador, |host| quitar(host, v)).map(|()| "Quitada"),
        _ => Ok(""),
    };
    let creada = (v["op"] == "crea").then_some(hecho.is_ok());
    let aviso = hecho.map_or_else(|e| e, str::to_owned);
    enviar(host, jugador, v["op"] == "abre", creada, &aviso);
}

/// La regla de la que habla la orden. Si el archivo cambió mientras tanto, ese nombre ya puede ser de otra.
fn esa(t: &Todo, v: &Value) -> Result<(String, Option<usize>), String> {
    let misma = reacciones(t).find(|(p, r, _)| v["id"] == p.nombre.as_str() && v["clave"] == clave(r));
    misma.map(|(p, ..)| (p.nombre.clone(), p.mia)).ok_or_else(|| "Esa regla ya no está".to_owned())
}

fn poner(host: &mut dyn ServerHost, v: &Value) -> Result<(), String> {
    let t = todo(host)?;
    let (nombre, _) = esa(&t, v)?;
    let si = v["si"] == true;
    if si {
        // Encendida puede no caber con las que se crearon entre tanto: no debe estropear otra.
        let regla = reacciones(&t).find(|(p, ..)| p.nombre == nombre).map(|(_, r, _)| r);
        let otras = t.reglas.iter().filter(|p| p.nombre != nombre).filter_map(Puesta::en_marcha);
        regla.map_or(Ok(()), |r| puro::cabe_con(otras, r)).map_err(super::panel::en_corto)?;
    }
    let archivo = nombre.split_once('#').map(|(a, _)| format!("{a}#"));
    let hermanas: Vec<String> = t
        .apagadas
        .iter()
        .map(|p| &p.nombre)
        .filter(|n| archivo.as_ref().is_some_and(|a| n.starts_with(a.as_str())))
        .cloned()
        .collect();
    super::cambiar_reglas(host, |archivo| puro::encender(archivo, &nombre, si, &hermanas))
}

fn quitar(host: &mut dyn ServerHost, v: &Value) -> Result<(), String> {
    let (_, mia) = esa(&*todo(host)?, v)?;
    let n = mia.ok_or("Esa regla la puso un mod: apágala")?;
    super::cambiar_reglas(host, |archivo| puro::quitar(archivo, n))
}
