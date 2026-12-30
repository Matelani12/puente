//! Lo que el juego ya tiene, dicho con las mismas formas que usa un mod: energía, líquidos y
//! objetos de cualquier bloque, vida, comida y niveles del jugador, y sucesos normales.
//! Así las reglas alcanzan también a mods que nunca oyeron hablar del puente.
use super::{Sitio, ocurrir, puro};
use mod_api::{
    Capability, Direction, ENERGY, EnergyHandler, EntityRef, FLUIDS, FluidResource, FluidStack, HostSide, HostTransaction, ITEMS, Identifier, ItemCraftedEvent, ItemResource, ItemStack,
    LevelRef, LivingDeathPostEvent, LivingEntityUseItemFinishEvent, PlayerDestroyedBlockEvent, PlayerRef, ResourceHandler, ServerHost, TransactionContext,
};
use serde_json::{Value, json};

const ENERGIA: &str = "puente:energia";
const VIDA: &str = "puente:vida";
const COMIDA: &str = "puente:comida";
const NIVELES: &str = "puente:niveles";
const FLUIDO: &str = "fluido:";
const OBJETO: &str = "objeto:";
/// Un almacén enorme no debe parar el juego.
const CASILLAS: usize = 512;

/// Las entradas del puente en cada forma.
pub fn entradas(forma: &str, servicio: &str) -> Vec<Value> {
    let cantidad = |id: &str, nombre: &str| json!({"id": id, "valor": {"nombre": nombre, "servicio": servicio}});
    let suceso = |id: &str, nombre: &str, campos: &[&str]| json!({"id": id, "valor": {"nombre": nombre, "campos": campos}});
    match forma {
        puro::RECURSO => vec![cantidad("energia", "Energía")],
        puro::VALOR_JUGADOR => vec![cantidad("vida", "Vida"), cantidad("comida", "Comida"), cantidad("niveles", "Niveles de experiencia")],
        puro::SUCESO => vec![
            suceso("matar", "Matar una criatura", &["criatura"]),
            suceso("romper", "Romper un bloque", &["bloque"]),
            suceso("consumir", "Comer o beber algo", &["objeto"]),
            suceso("fabricar", "Fabricar en la mesa", &["objeto", "cantidad"]),
        ],
        _ => Vec::new(),
    }
}

pub fn es_del_juego(nombre: &str) -> bool {
    [ENERGIA, VIDA, COMIDA, NIVELES].contains(&nombre) || nombre.starts_with(FLUIDO) || nombre.starts_with(OBJETO)
}

// ---- Jugadores y sitios ----

pub fn texto_de_uuid(n: u128) -> String {
    let h = format!("{n:032x}");
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

pub fn dimension(host: &dyn ServerHost, nivel: LevelRef) -> String {
    nivel.dimension().id(host).unwrap_or("?").to_owned()
}

fn niveles(host: &dyn ServerHost) -> Vec<LevelRef> {
    let mut todos = Vec::new();
    let _ = host.levels().visit_levels(&mut |l| {
        todos.push(l);
        std::ops::ControlFlow::Continue(())
    });
    todos
}

/// El mundo del bloque que está en su turno.
pub fn nivel_de_aqui(host: &dyn ServerHost) -> Option<LevelRef> {
    host.level(host.dimension())
}

/// El cuerpo del jugador ahora mismo; nada mientras no lo tenga. Es el único sitio que lo pide:
/// en el Sunrise nuevo cambia solo esta línea (ver `herramientas/puente_pc.sh`).
pub fn cuerpo(_host: &dyn ServerHost, jugador: PlayerRef) -> Option<EntityRef> {
    Some(jugador.entity())
}

pub fn donde_esta(host: &dyn ServerHost, jugador: PlayerRef) -> Option<(LevelRef, [i32; 3])> {
    let e = cuerpo(host, jugador)?;
    Some((e.level(host)?, e.block_position(host)?))
}

/// `jugador`, `dimension` + `pos` y `lado`, como los escribe un mod. Un jugador sin
/// posición dicha cuenta donde está.
pub fn sitio(host: &mut dyn ServerHost, v: &Value) -> Result<Sitio, String> {
    let mut sitio = Sitio::default();
    if let Some(j) = v.get("jugador").filter(|j| !j.is_null()) {
        let uuid = j.as_str().and_then(|t| u128::from_str_radix(&t.replace('-', ""), 16).ok()).ok_or("«jugador» no es un UUID")?;
        sitio.jugador = host.player(uuid);
    }
    if let Some(p) = v.get("pos").filter(|p| !p.is_null()) {
        let n: Vec<i32> = p.as_array().into_iter().flatten().filter_map(|n| i32::try_from(n.as_i64()?).ok()).collect();
        let pos: [i32; 3] = n.try_into().map_err(|_| "«pos» debe ser [x, y, z]")?;
        let id = v["dimension"].as_str().ok_or("con «pos» falta «dimension»")?;
        sitio.lugar = niveles(host).into_iter().find(|l| l.dimension().id(host) == Some(id)).map(|l| (l, pos));
    } else if let Some(j) = sitio.jugador {
        sitio.lugar = donde_esta(host, j);
    }
    sitio.lado = v["lado"].as_str().and_then(lado);
    Ok(sitio)
}

const LADOS: [(&str, Direction); 6] = [
    ("down", Direction::Down),
    ("up", Direction::Up),
    ("north", Direction::North),
    ("south", Direction::South),
    ("west", Direction::West),
    ("east", Direction::East),
];

pub fn lado(nombre: &str) -> Option<Direction> {
    LADOS.iter().find(|(n, _)| *n == nombre).map(|(_, d)| *d)
}

pub fn nombre_de_lado(d: Direction) -> &'static str {
    LADOS.iter().find(|(_, x)| *x == d).map_or("up", |(n, _)| n)
}

// ---- Cantidades ----

type Leido = Result<Option<(i64, Option<i64>)>, String>;

/// Lo que hay, si es algo del juego; `None` si lo lleva un mod.
pub fn leer(host: &mut dyn ServerHost, nombre: &str, s: &Sitio) -> Option<Leido> {
    if !es_del_juego(nombre) {
        return None;
    }
    Some(Ok(match nombre {
        VIDA => vivo(host, s).and_then(|v| Some((v.health(host)?.ceil() as i64, v.max_health(host).map(|m| m as i64)))),
        COMIDA => s.jugador.and_then(|j| j.food(host)).map(|f| (i64::from(f.level), Some(20))),
        NIVELES => s.jugador.and_then(|j| j.experience(host)).map(|x| (i64::from(x.level), None)),
        ENERGIA => energia(host, s).map(|h| (i64::from(h.amount(host)), Some(i64::from(h.capacity(host))))),
        _ => match recurso(host, nombre) {
            Err(e) => return Some(Err(e)),
            Ok(Recurso::Fluido(r)) => fluidos(host, s).map(|h| dentro(host, &h, &r)),
            Ok(Recurso::Objeto(r)) => objetos(host, s).map(|h| dentro(host, &h, &r)),
        },
    }))
}

pub fn sumar(host: &mut dyn ServerHost, nombre: &str, s: &Sitio, n: i64, simular: bool) -> Option<Result<i64, String>> {
    if !es_del_juego(nombre) {
        return None;
    }
    Some(match nombre {
        VIDA => Ok(sumar_vida(host, s, n, simular)),
        COMIDA => Ok(sumar_nivel(host, s, n, simular, 20, |j, h| j.food(h).map(|f| f.level), |j, h, x| j.set_food_level(h, x))),
        NIVELES => {
            Ok(sumar_nivel(host, s, n, simular, i32::MAX, |j, h| j.experience(h).map(|x| x.level), |j, h, x| j.set_experience_levels(h, x)))
        }
        ENERGIA => Ok(energia(host, s).map_or(0, |h| {
            en_transaccion(host, n, simular, &|host, tx, n| h.insert(host, tx, n).unwrap_or(0), &|host, tx, n| h.extract(host, tx, n).unwrap_or(0))
        })),
        _ => recurso(host, nombre).map(|r| match r {
            Recurso::Fluido(r) => fluidos(host, s).map_or(0, |h| mover(host, &h, &r, n, simular)),
            Recurso::Objeto(r) => objetos(host, s).map_or(0, |h| mover(host, &h, &r, n, simular)),
        }),
    })
}

fn vivo(host: &dyn ServerHost, s: &Sitio) -> Option<mod_api::LivingRef> {
    host.living(cuerpo(host, s.jugador?)?)
}

/// Quitar vida así no mata: deja al menos medio corazón.
fn sumar_vida(host: &mut dyn ServerHost, s: &Sitio, n: i64, simular: bool) -> i64 {
    let Some(v) = vivo(host, s) else { return 0 };
    let (Some(hay), Some(max)) = (v.health(host), v.max_health(host)) else { return 0 };
    if hay <= 0.0 {
        return 0;
    }
    let cabe = if n > 0 { (max - hay).ceil() as i64 } else { (hay - 1.0).floor() as i64 }.max(0);
    let hecho = n.signum() * n.abs().min(cabe);
    if hecho != 0 && !simular && !v.set_health(host, (hay + hecho as f32).min(max)) {
        return 0;
    }
    hecho
}

fn sumar_nivel(
    host: &mut dyn ServerHost,
    s: &Sitio,
    n: i64,
    simular: bool,
    max: i32,
    lee: impl Fn(PlayerRef, &dyn ServerHost) -> Option<i32>,
    pone: impl Fn(PlayerRef, &mut dyn ServerHost, i32) -> bool,
) -> i64 {
    let Some((j, hay)) = s.jugador.and_then(|j| Some((j, lee(j, host)?))) else { return 0 };
    let nuevo = (i64::from(hay) + n).clamp(0, i64::from(max)) as i32;
    let hecho = i64::from(nuevo) - i64::from(hay);
    // Quien ya pasaba del máximo no pierde al sumarle.
    if hecho.signum() != n.signum() || (!simular && !pone(j, host, nuevo)) { 0 } else { hecho }
}

/// Lo que un bloque diga de más no cuenta: solo hasta lo pedido.
type Mueve<'a> = &'a dyn Fn(&mut dyn ServerHost, &TransactionContext, u32) -> u32;

/// Mete o saca dentro de una transacción del juego; ensayar es hacerlo y deshacerlo.
fn en_transaccion(host: &mut dyn ServerHost, n: i64, simular: bool, mete: Mueve, saca: Mueve) -> i64 {
    let cuanto = u32::try_from(n.unsigned_abs()).unwrap_or(u32::MAX);
    let mut hecho = 0;
    let fin = host.transaction(|host, tx| {
        hecho = if n > 0 { i64::from(mete(host, tx, cuanto).min(cuanto)) } else { -i64::from(saca(host, tx, cuanto).min(cuanto)) };
        if simular { Err(()) } else { Ok(()) }
    });
    if simular || fin.is_ok() { hecho } else { 0 }
}

fn cargado(host: &dyn ServerHost, s: &Sitio) -> Option<(LevelRef, [i32; 3])> {
    s.lugar.filter(|(l, pos)| l.is_loaded(host, *pos))
}

fn energia(host: &mut dyn ServerHost, s: &Sitio) -> Option<Capability<dyn EnergyHandler>> {
    let (l, pos) = cargado(host, s)?;
    l.capability(host, &ENERGY, pos, s.lado)
}

fn fluidos(host: &mut dyn ServerHost, s: &Sitio) -> Option<Capability<dyn ResourceHandler<FluidResource>>> {
    let (l, pos) = cargado(host, s)?;
    l.capability(host, &FLUIDS, pos, s.lado)
}

fn objetos(host: &mut dyn ServerHost, s: &Sitio) -> Option<Capability<dyn ResourceHandler<ItemResource>>> {
    let (l, pos) = cargado(host, s)?;
    l.capability(host, &ITEMS, pos, s.lado)
}

enum Recurso {
    Fluido(FluidResource),
    Objeto(ItemResource),
}

fn recurso(host: &dyn ServerHost, nombre: &str) -> Result<Recurso, String> {
    let no_hay = || format!("no existe {nombre}");
    if let Some(id) = nombre.strip_prefix(FLUIDO) {
        let clave = host.fluid_key(id).ok_or_else(no_hay)?;
        return Ok(Recurso::Fluido(FluidResource::of(&FluidStack::new(clave, 1))));
    }
    let id = Identifier::parse(nombre.trim_start_matches(OBJETO)).map_err(|_| no_hay())?;
    let clave = host.item_key(&id).ok_or_else(no_hay)?;
    let uno = ItemStack::new(clave, 1).ok_or_else(no_hay)?;
    Ok(Recurso::Objeto(ItemResource::of(&uno)))
}

fn dentro<R: PartialEq>(host: &mut dyn ServerHost, h: &Capability<dyn ResourceHandler<R>>, r: &R) -> (i64, Option<i64>) {
    let mut hay = 0;
    for i in 0..h.size(host) {
        if h.resource(host, i).as_ref() == Some(r) {
            hay += i64::from(h.amount(host, i));
        }
    }
    (hay, None)
}

fn mover<R>(host: &mut dyn ServerHost, h: &Capability<dyn ResourceHandler<R>>, r: &R, n: i64, simular: bool) -> i64 {
    en_transaccion(host, n, simular, &|host, tx, n| h.insert(host, tx, r, n).unwrap_or(0), &|host, tx, n| h.extract(host, tx, r, n).unwrap_or(0))
}

/// Los objetos y líquidos que hay ahí dentro, sin repetir.
pub fn contenido(host: &mut dyn ServerHost, s: &Sitio) -> Vec<String> {
    let mut ids = std::collections::BTreeSet::new();
    if let Some(h) = fluidos(host, s) {
        for i in 0..h.size(host).min(CASILLAS) {
            let id = h.resource(host, i).and_then(|r| r.fluid().key().and_then(|f| f.id(host).map(str::to_owned)));
            ids.extend(id.map(|id| format!("{FLUIDO}{id}")));
        }
    }
    if let Some(h) = objetos(host, s) {
        for i in 0..h.size(host).min(CASILLAS) {
            let id = h.resource(host, i).and_then(|r| r.item().id(host).map(str::to_owned));
            ids.extend(id.map(|id| format!("{OBJETO}{id}")));
        }
    }
    ids.into_iter().collect()
}

/// Cuántos caben en una casilla. Uno solo: herramientas, cubos y cosas así.
pub fn monton(host: &dyn ServerHost, objeto: &str) -> i64 {
    let clave = Identifier::parse(objeto).ok().and_then(|id| host.item_key(&id));
    clave.and_then(|k| host.max_stack_size(k)).map_or(1, i64::from)
}

/// Cuánto arde en un horno, en turnos.
pub fn arde(host: &dyn ServerHost, objeto: &str) -> i32 {
    let clave = Identifier::parse(objeto).ok().and_then(|id| host.item_key(&id));
    clave.and_then(|k| host.item_burn_time(k)).unwrap_or(0)
}

/// Lo que lleva encima, y el líquido de los cubos: sirve de muestra para elegir qué dar.
pub fn lo_que_lleva(host: &dyn ServerHost, j: PlayerRef) -> Vec<String> {
    let objetos: std::collections::BTreeSet<String> =
        j.with_inventory(host, |v| v.iter().filter_map(|(_, p)| p.item().id(host).map(str::to_owned)).collect()).unwrap_or_default();
    let cubos = objetos.iter().filter_map(|o| o.strip_suffix("_bucket")).filter(|f| host.fluid_key(f).is_some()).map(|f| format!("{FLUIDO}{f}"));
    cubos.chain(objetos.iter().map(|o| format!("{OBJETO}{o}"))).collect()
}

// ---- Sucesos ----

fn contar(host: &mut dyn ServerHost, suceso: &str, jugador: Option<PlayerRef>, lugar: Option<(LevelRef, [i32; 3])>, valor: Value) {
    let Some(jugador) = jugador else { return };
    let sitio = Sitio { lugar: lugar.or_else(|| donde_esta(host, jugador)), jugador: Some(jugador), lado: None };
    ocurrir(host, suceso, &valor, &sitio);
}

pub fn muerte(host: &mut dyn ServerHost, e: &LivingDeathPostEvent<'_>) {
    let Some(jugador) = e.credited_player.and_then(|u| host.player(u)) else { return };
    let victima = host.entity(e.entity);
    let lugar = victima.and_then(|v| Some((v.level(host)?, v.block_position(host)?)));
    contar(host, "puente:matar", Some(jugador), lugar, json!({"criatura": e.kind}));
}

pub fn rotura(host: HostSide, e: &PlayerDestroyedBlockEvent) {
    let HostSide::Server(host) = host else { return };
    let Some(jugador) = host.players().acting_player() else { return };
    let bloque = e.state.block().id(host).map(str::to_owned);
    let lugar = cuerpo(host, jugador).and_then(|c| c.level(host)).map(|l| (l, e.pos));
    contar(host, "puente:romper", Some(jugador), lugar, json!({"bloque": bloque}));
}

pub fn consumo(host: HostSide, e: &LivingEntityUseItemFinishEvent<'_>) {
    let HostSide::Server(host) = host else { return };
    // Catalejos y arcos también se «terminan de usar»: solo cuenta lo que se come o se bebe.
    let consumible = "minecraft:consumable";
    let propio = e.stack.components().is_some_and(|c| c.as_nbt().contains_key(&consumible.into()));
    if !propio && host.item_default_component(e.stack.item(), consumible).is_none() {
        return;
    }
    let jugador = e
        .entity
        .and_then(|id| host.entity(u32::try_from(id).ok()?))
        .and_then(|e| host.living(e))
        .and_then(|l| l.player(host));
    let objeto = e.stack.item().id(host).map(str::to_owned);
    contar(host, "puente:consumir", jugador, None, json!({"objeto": objeto}));
}

pub fn fabricado(host: &mut dyn ServerHost, e: &ItemCraftedEvent<'_>) {
    let jugador = host.player(e.player);
    let objeto = e.stack.item().id(host).map(str::to_owned);
    contar(host, "puente:fabricar", jugador, None, json!({"objeto": objeto, "cantidad": e.stack.count()}));
}
