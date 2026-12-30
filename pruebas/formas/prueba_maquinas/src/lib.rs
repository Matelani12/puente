//! Compresores que guardan presión. Mod inventado (CC0). No nombra a ningún otro mod: solo conoce las formas del puente.
use mod_api::{Command, CommandArgumentValue, CommandInvocation, CommandSource, Hooks, HostRegistries, LevelRef, ModEnergyBuffer, RegisterCommandsEvent, Registrar, RegistrationContext, RegistryKey, RegistryOptions, ServerHost, ServerStartedEvent};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

// Contrato v1: copiado a mano, igual en cada mod.
type Puerta = Arc<dyn Fn(&mut dyn ServerHost, &str, &str) -> Result<String, String> + Send + Sync>;
const PUERTA: RegistryKey<Puerta> = RegistryKey::new("prueba_maquinas:puerta_v1");
const PUENTE: RegistryKey<Puerta> = RegistryKey::new("puente:puerta_v1");

fn puente(host: &mut dyn ServerHost, op: &str, entrada: Value) -> Result<Value, String> {
    let puerta = host.registry(PUENTE).and_then(|r| r.by_id("puente:puerta").map(|(_, p)| p.clone())).ok_or("sin puente")?;
    serde_json::from_str(&puerta(host, op, &entrada.to_string())?).map_err(|e| e.to_string())
}

/// Lo guardado: por jugador (su UUID) o por sitio («dimensión x y z»).
static GUARDADO: Mutex<Option<HashMap<String, i64>>> = Mutex::new(None);

fn ver(clave: &str, inicial: i64) -> i64 {
    GUARDADO.lock().unwrap().get_or_insert_default().get(clave).copied().unwrap_or(inicial)
}
fn poner(clave: &str, n: i64) {
    GUARDADO.lock().unwrap().get_or_insert_default().insert(clave.to_owned(), n);
}

/// Lee o suma entre `min` y `max`; devuelve lo que cambió de verdad.
fn cantidad(clave: &str, inicial: i64, min: i64, max: i64, args: &Value) -> Result<String, String> {
    let hay = ver(clave, inicial);
    if args["op"] == "leer" {
        return Ok(json!({"cantidad": hay, "max": max}).to_string());
    }
    let nuevo = (hay + args["cantidad"].as_i64().ok_or("falta cantidad")?).clamp(min, max);
    if args["simular"] != true {
        poner(clave, nuevo);
    }
    Ok(json!({"sumado": nuevo - hay}).to_string())
}

fn sitio(args: &Value) -> String {
    format!("{} {}", args["dimension"].as_str().unwrap_or("?"), args["pos"])
}
fn sitio_de(host: &dyn ServerHost, l: LevelRef, p: [i32; 3]) -> String {
    format!("{} {}", l.dimension().id(host).unwrap_or("?"), json!(p))
}
fn numero(c: &CommandInvocation) -> i64 {
    if let Some(CommandArgumentValue::Integer(n)) = c.argument("n") { i64::from(*n) } else { 0 }
}
fn pos(c: &CommandInvocation) -> [i32; 3] {
    if let Some(CommandArgumentValue::BlockPos(p)) = c.argument("pos") { *p } else { [0; 3] }
}

fn nivel(host: &dyn ServerHost, id: &str) -> Option<LevelRef> {
    let mut todos = vec![];
    let _ = host.levels().visit_levels(&mut |l| { todos.push(l); std::ops::ControlFlow::Continue(()) });
    todos.into_iter().find(|l| l.dimension().id(host) == Some(id))
}
/// Si en ese sitio está mi bloque.
fn mio(host: &dyn ServerHost, args: &Value, bloque: &str) -> bool {
    let p: Vec<i32> = args["pos"].as_array().into_iter().flatten().filter_map(|n| n.as_i64().map(|n| n as i32)).collect();
    let (Some(l), &[x, y, z]) = (args["dimension"].as_str().and_then(|d| nivel(host, d)), &p[..]) else { return false };
    l.block_state(host, [x, y, z]).and_then(|s| s.block().id(host).map(|b| b == bloque)).unwrap_or(false)
}

fn puerta(host: &mut dyn ServerHost, op: &str, entrada: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(entrada).map_err(|e| e.to_string())?;
    let args = &v["args"];
    match op {
        "anuncio" => Ok(json!({
            "contrato": [1, 0], "mod": "prueba_maquinas", "version": env!("CARGO_PKG_VERSION"),
            "datos": [{"tipo": "puente:recurso", "version": [1, 0]}, {"tipo": "puente:suceso", "version": [1, 0]}],
            "servicios": [{"nombre": "prueba_maquinas:cantidad", "firma": "puente:cantidad", "version": [1, 0]}],
        }).to_string()),
        "datos" => Ok(match v["tipo"].as_str().unwrap_or("") {
            "puente:recurso" => json!([{"id": "presion", "valor": {"nombre": "Presión", "unidad": "bar", "servicio": "prueba_maquinas:cantidad"}}]),
            "puente:suceso" => json!([{"id": "escape", "valor": {"nombre": "Escape de presión", "campos": ["cuanto"]}}]),
            _ => json!([]),
        }.to_string()),
        "servicio" => match args["nombre"].as_str().unwrap_or("") {
            "prueba_maquinas:presion" if mio(host, args, "prueba_maquinas:compresor") => cantidad(&sitio(args), 0, 0, 1000, args),
            "prueba_maquinas:presion" => Ok(if args["op"] == "leer" { json!({"cantidad": null}) } else { json!({"sumado": 0}) }.to_string()),
            otro => Err(format!("no tengo {otro}")),
        },
        _ => Ok("{}".to_owned()),
    }
}

#[derive(Default)]
struct Inventado;

#[mod_api::sunrise_mod]
impl Hooks for Inventado {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.declare_registry(PUERTA, RegistryOptions::new());
        r.register_entry(PUERTA, "prueba_maquinas:puerta", Arc::new(puerta));
        // Una batería normal del juego: a propósito, no se la cuenta al puente.
        let _ = r.block_entity_type("bateria").blocks(&["prueba_maquinas:bateria"]).build();
        let bateria = r.block_key("prueba_maquinas:bateria");
        r.block_energy(&bateria, ModEnergyBuffer { capacity: 10_000, max_insert: 500, max_extract: 500, insert_faces: [true; 6], extract_faces: [true; 6] });
    }
    fn server_started(&self, _: &mut dyn ServerHost, _: &mut ServerStartedEvent) {
        GUARDADO.lock().unwrap().take();
    }
    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("maquinas pon <pos:block_pos> <n:integer>").executes(|host: &mut dyn ServerHost, s: &CommandSource, c: &CommandInvocation| {
            let CommandSource::Player { player, .. } = s else { return Ok(0) };
            let Some(l) = player.entity().level(host) else { return Ok(0) };
            poner(&sitio_de(host, l, pos(c)), numero(c));
            Ok(1)
        }));
        event.commands.push(Command::new("maquinas ver <pos:block_pos>").executes(|host: &mut dyn ServerHost, s: &CommandSource, c: &CommandInvocation| {
            let CommandSource::Player { player, .. } = s else { return Ok(0) };
            let Some(l) = player.entity().level(host) else { return Ok(0) };
            log::info!("[maquinas] presion {}", ver(&sitio_de(host, l, pos(c)), 0));
            Ok(1)
        }));
        event.commands.push(Command::new("maquinas escape <pos:block_pos>").executes(|host: &mut dyn ServerHost, s: &CommandSource, c: &CommandInvocation| {
            let CommandSource::Player { player, .. } = s else { return Ok(0) };
            let Some(l) = player.entity().level(host) else { return Ok(0) };
            let clave = sitio_de(host, l, pos(c));
            let cuanto = ver(&clave, 0);
            poner(&clave, 0);
            let dimension = l.dimension().id(host).unwrap_or("?").to_owned();
            let _ = puente(host, "avisar", json!({"tipo": "puente:suceso", "origen": "prueba_maquinas", "valor": {"suceso": "escape", "dimension": dimension, "pos": pos(c), "cuanto": cuanto}}));
            log::info!("[maquinas] escape de {cuanto}");
            Ok(1)
        }));
    }
}
