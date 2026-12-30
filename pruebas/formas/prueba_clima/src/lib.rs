//! Temperatura de cada sitio y sed del jugador. Mod inventado (CC0). No nombra a ningún otro mod: solo conoce las formas del puente.
use mod_api::{Command, CommandArgumentValue, CommandInvocation, CommandSource, Hooks, HostRegistries, RegisterCommandsEvent, Registrar, RegistrationContext, RegistryKey, RegistryOptions, ServerHost, ServerStartedEvent};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

// Contrato v1: copiado a mano, igual en cada mod.
type Puerta = Arc<dyn Fn(&mut dyn ServerHost, &str, &str) -> Result<String, String> + Send + Sync>;
const PUERTA: RegistryKey<Puerta> = RegistryKey::new("prueba_clima:puerta_v1");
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

fn zona(dimension: &str, x: i64, z: i64) -> String {
    format!("{dimension} {} {}", x.div_euclid(16), z.div_euclid(16))
}
fn numero(c: &CommandInvocation) -> i64 {
    if let Some(CommandArgumentValue::Integer(n)) = c.argument("n") { i64::from(*n) } else { 0 }
}
fn puerta(host: &mut dyn ServerHost, op: &str, entrada: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(entrada).map_err(|e| e.to_string())?;
    let args = &v["args"];
    match op {
        "anuncio" => Ok(json!({
            "contrato": [1, 0], "mod": "prueba_clima", "version": env!("CARGO_PKG_VERSION"),
            "datos": [{"tipo": "puente:estado_lugar", "version": [1, 0]}, {"tipo": "puente:valor_jugador", "version": [1, 0]}, {"tipo": "puente:suceso", "version": [1, 0]}],
            "servicios": [{"nombre": "prueba_clima:cantidad", "firma": "puente:cantidad", "version": [1, 0]}],
        }).to_string()),
        "datos" => Ok(match v["tipo"].as_str().unwrap_or("") {
            "puente:estado_lugar" => json!([{"id": "temperatura", "valor": {"nombre": "Temperatura", "servicio": "prueba_clima:cantidad"}}]),
            "puente:valor_jugador" => json!([{"id": "sed", "valor": {"nombre": "Sed", "servicio": "prueba_clima:cantidad"}}]),
            "puente:suceso" => json!([{"id": "cambio", "valor": {"nombre": "Cambia la temperatura", "campos": ["cuanto"]}}]),
            _ => json!([]),
        }.to_string()),
        "servicio" => match args["nombre"].as_str().unwrap_or("") {
            // Toda la zona (un chunk) comparte temperatura.
            "prueba_clima:temperatura" => {
                let r = cantidad(&zona(args["dimension"].as_str().unwrap_or("?"), args["pos"][0].as_i64().unwrap_or(0), args["pos"][2].as_i64().unwrap_or(0)), 20, -50, 500, args);
                // Avisa de cada cambio: una regla que vuelva a cambiarla no debe dar vueltas sin fin.
                if args["op"] == "sumar" && args["simular"] != true {
                    let _ = puente(host, "avisar", json!({"tipo": "puente:suceso", "origen": "prueba_clima", "valor": {"suceso": "cambio", "dimension": args["dimension"], "pos": args["pos"], "cuanto": args["cantidad"]}}));
                }
                r
            }
            "prueba_clima:sed" => cantidad(&u128::from_str_radix(&args["jugador"].as_str().unwrap_or("").replace('-', ""), 16).map_err(|e| e.to_string())?.to_string(), 0, 0, 20, args),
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
        r.register_entry(PUERTA, "prueba_clima:puerta", Arc::new(puerta));
    }
    fn server_started(&self, _: &mut dyn ServerHost, _: &mut ServerStartedEvent) {
        GUARDADO.lock().unwrap().take();
    }
    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("clima ver").executes(|host: &mut dyn ServerHost, s: &CommandSource, _: &CommandInvocation| {
            let CommandSource::Player { player, .. } = s else { return Ok(0) };
            let yo = player.uuid().to_string();
            let (Some(l), Some(p)) = (player.entity().level(host), player.entity().block_position(host)) else { return Ok(0) };
            let t = ver(&zona(l.dimension().id(host).unwrap_or("?"), i64::from(p[0]), i64::from(p[2])), 20);
            log::info!("[clima] temperatura {t} sed {}", ver(&yo, 0));
            Ok(1)
        }));
        event.commands.push(Command::new("clima pon <n:integer>").executes(|host: &mut dyn ServerHost, s: &CommandSource, c: &CommandInvocation| {
            let CommandSource::Player { player, .. } = s else { return Ok(0) };
            let (Some(l), Some(p)) = (player.entity().level(host), player.entity().block_position(host)) else { return Ok(0) };
            poner(&zona(l.dimension().id(host).unwrap_or("?"), i64::from(p[0]), i64::from(p[2])), numero(c));
            Ok(1)
        }));
    }
}
