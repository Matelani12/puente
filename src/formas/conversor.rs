//! El conversor: un bloque que cada segundo toma del bloque de detrás y da al de delante
//! según las reglas de `convierte`. Sin reglas no hace nada.
use super::{Sitio, Todo, convertir, juego, leer, puro::Regla, todo};
use mod_api::{
    BlockEntityPart, BlockEntityTickEvent, BlockMetadata, BlockPart, BlockState, Direction, Host, HostBlockStates, HostSide, InteractionResult, LevelRef, LevelSide, PlacementSource, Registrar, ServerHost,
    StateForPlacementEvent, Text, UseWithoutItemEvent,
};

use std::sync::{Mutex, MutexGuard};

const BLOQUE: &str = "puente:conversor";

pub fn registrar(r: &mut dyn Registrar) {
    let tipo = r.block_entity_type("conversor").blocks(&[BLOQUE]).build();
    if let Err(error) = r.block_entity_part(&tipo, Conversor) {
        log::warn!("puente: el conversor no se pudo registrar: {error:?}");
    }
}

struct Conversor;

fn hacia(host: &dyn Host, estado: BlockState) -> Option<Direction> {
    host.block_states().property(estado, "facing").ok().flatten().and_then(juego::lado)
}

/// De dónde toma y a dónde da.
fn vecinos(nivel: LevelRef, pos: [i32; 3], d: Direction) -> (Sitio, Sitio) {
    let en = |d: Direction| {
        let n = d.normal();
        Sitio { jugador: None, lugar: Some((nivel, [pos[0] + n[0], pos[1] + n[1], pos[2] + n[2]])), lado: Some(d.opposite()) }
    };
    (en(d.opposite()), en(d))
}

#[mod_api::sunrise_part]
impl BlockPart for Conversor {
    /// Se pone con la espalda contra el bloque que se toca: ese es el que da. Tocando el
    /// suelo o el techo da hacia donde mira el jugador, salvo si va agachado.
    fn state_for_placement(&self, level: LevelSide, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let host = match level {
            LevelSide::Server(h) | LevelSide::Client(h) => h,
        };
        let cara = event.context.face;
        let lado = match event.context.source {
            PlacementSource::Player { yaw, sneaking: false, .. } if matches!(cara, Direction::Up | Direction::Down) => {
                [Direction::South, Direction::West, Direction::North, Direction::East][(yaw / 90.0).round().rem_euclid(4.0) as usize % 4]
            }
            _ => cara,
        };
        host.block_states().with(event.state, "facing", juego::nombre_de_lado(lado)).ok().map(Some)
    }

    /// Tocarlo con la mano dice qué ve a cada lado y qué hace.
    fn use_without_item(&self, host: HostSide, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return Some(InteractionResult::Success) };
        let jugador = host.player(event.click.player)?;
        let nivel = jugador.entity().level(host)?;
        let p = event.click.pos;
        let (de, a) = vecinos(nivel, p, hacia(host, event.state)?);
        let en = crate::idioma::de_jugador(jugador.uuid());
        for linea in mirar(host, en, &de, &a) {
            let _ = jugador.tell(host, Text::literal(crate::idioma::decir(en, &linea)));
        }
        Some(InteractionResult::Success)
    }
}

fn mirar(host: &mut dyn ServerHost, en: bool, de: &Sitio, a: &Sitio) -> Vec<String> {
    let t = match todo(host) {
        Ok(t) => t,
        Err(e) => return vec![e],
    };
    let mut lineas = Vec::new();
    for p in &t.reglas {
        let Some(r @ Regla::Conversion(c)) = p.en_marcha() else { continue };
        let (Ok(Some((hay, _))), Ok(Some((tiene, max)))) = (leer(host, &t, &c.de, de), leer(host, &t, &c.a, a)) else { continue };
        lineas.push(r.explicar(en));
        let max = max.map_or_else(String::new, |m| format!("/{m}"));
        lineas.push(format!(" Detrás: {hay} ({}). Delante: {tiene}{max} ({}).", t.titulo(&c.de), t.titulo(&c.a)));
    }
    if lineas.is_empty() {
        lineas.push("Ninguna regla une lo que hay detrás con lo que hay delante. Mira /puente reglas".to_owned());
    }
    lineas
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Conversor {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some(pos) = event.subject.with_view(|view| view.position()) else { return };
        let host = event.subject.host();
        let Some(nivel) = juego::nivel_de_aqui(host) else { return };
        // Una vez por segundo, y no todos en el mismo instante.
        let turno = pos.iter().fold(0i64, |s, n| s + i64::from(*n));
        if (nivel.game_time(host).unwrap_or(0) + turno).rem_euclid(20) != 0 {
            return;
        }
        let Some(d) = nivel.block_state(host, pos).and_then(|s| hacia(host, s)) else { return };
        let Ok(t) = todo(host) else { return };
        hacer(host, &t, (nivel, pos, d), false);
        if t.reglas.iter().any(|p| matches!(p.en_marcha(), Some(Regla::Conversion(c)) if t.adaptada(c))) {
            pendientes().push((nivel, pos));
        }
    }
}

fn hacer(host: &mut dyn ServerHost, t: &Todo, (nivel, pos, d): (LevelRef, [i32; 3], Direction), adaptadas: bool) {
    let (de, a) = vecinos(nivel, pos, d);
    let _peticion = crate::nucleo::puro::Peticion::abrir();
    for p in &t.reglas {
        let Some(Regla::Conversion(c)) = p.en_marcha() else { continue };
        if t.adaptada(c) != adaptadas {
            continue;
        }
        if let Err(error) = convertir(host, t, c, &de, &a) {
            crate::nucleo::anotar(format!("la regla {} falló: {error}", p.nombre));
        }
    }
}

/// Los conversores con reglas de adaptadores. Se hacen al empezar el turno siguiente, que es
/// cuando el juego hace las órdenes, y no mientras los bloques trabajan.
static PENDIENTES: Mutex<Vec<(LevelRef, [i32; 3])>> = Mutex::new(Vec::new());

fn pendientes() -> MutexGuard<'static, Vec<(LevelRef, [i32; 3])>> {
    PENDIENTES.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn pulso(host: &mut dyn ServerHost, t: &Todo) {
    let todos = std::mem::take(&mut *pendientes());
    for (nivel, pos) in todos {
        // Entre un turno y otro pueden haberlo quitado.
        let estado = nivel.block_state(host, pos).filter(|s| nivel.is_loaded(host, pos) && s.block().id(host) == Some(BLOQUE));
        if let Some(d) = estado.and_then(|s| hacia(host, s)) {
            hacer(host, t, (nivel, pos, d), true);
        }
    }
}
