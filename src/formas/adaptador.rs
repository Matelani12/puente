//! Adaptadores: un archivo dice en qué dato de un bloque o de un jugador está una cantidad, y con
//! eso las reglas la usan aunque ese mod no conozca el puente. Lo de un bloque se lee y se cambia
//! con la orden `/data`: es lo único de fuera que habla con el mod dueño, que puede llevar sus
//! números en memoria. Lo de un jugador está en sus datos sueltos o en un marcador.
use super::{Sitio, Todo, juego, puro};
use mod_api::{Compound, LevelRef, PlayerRef, ScoreHolder, ServerHost, Tag};
use puro::{Adaptador, Numero, Origen};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;
use std::sync::{Mutex, MutexGuard};

fn camino(a: &Adaptador) -> String {
    // `leer_adaptador` no deja comillas ni barras en los nombres.
    a.dato.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(".")
}

fn orden(host: &mut dyn ServerHost, (nivel, [x, y, z]): Bloque, hace: &str, resto: &str) -> Option<String> {
    let mundo = juego::dimension(host, nivel);
    let r = host.commands().run_command_with_output(&format!("execute in {mundo} run data {hace} block {x} {y} {z} {resto}"));
    r.success.then(|| r.feedback.join("\n"))
}

/// Todos sus datos, como los enseña la orden; `None` si no guarda nada.
pub fn todo_lo_que_guarda(host: &mut dyn ServerHost, lugar: Bloque) -> Option<String> {
    let texto = orden(host, lugar, "get", "")?;
    Some(texto[texto.find('{')?..].to_owned())
}

// ---- Lo del jugador ----

fn numero(t: &Tag) -> Option<Numero> {
    let (valor, tipo) = match t {
        Tag::Byte(n) => (f64::from(*n), Some('b')),
        Tag::Short(n) => (f64::from(*n), Some('s')),
        Tag::Int(n) => (f64::from(*n), None),
        Tag::Long(n) => (*n as f64, Some('L')),
        Tag::Float(n) => (f64::from(f32::from_bits(*n)), Some('f')),
        Tag::Double(n) => (f64::from_bits(*n), Some('d')),
        _ => return None,
    };
    valor.is_finite().then(|| Numero::con_tipo(valor, tipo))
}

/// `false` si ahí no hay un número.
fn poner_numero(t: &mut Tag, valor: f64) -> bool {
    match t {
        Tag::Byte(n) => *n = valor as i8,
        Tag::Short(n) => *n = valor as i16,
        Tag::Int(n) => *n = valor as i32,
        Tag::Long(n) => *n = valor as i64,
        Tag::Float(n) => *n = (valor as f32).to_bits(),
        Tag::Double(n) => *n = valor.to_bits(),
        _ => return false,
    }
    true
}

/// Los números que los mods dejaron sueltos en un jugador, con su camino.
pub fn sueltos(host: &dyn ServerHost, j: PlayerRef) -> BTreeMap<String, Numero> {
    fn grupo(c: &Compound, antes: &str, hondo: usize, sale: &mut BTreeMap<String, Numero>) {
        for (clave, t) in c {
            // Un punto en el nombre no se distinguiría de «dentro de».
            let Some(clave) = clave.to_string().ok().filter(|c| !c.is_empty() && !c.contains(['.', '"', '\\'])) else { continue };
            let camino = if antes.is_empty() { clave } else { format!("{antes}.{clave}") };
            match t {
                Tag::Compound(c) if hondo < 8 => grupo(c, &camino, hondo + 1, sale),
                t => sale.extend(numero(t).map(|n| (camino, n))),
            }
        }
    }
    let mut sale = BTreeMap::new();
    if let Some(c) = j.persistent_data(host) {
        grupo(c, "", 0, &mut sale);
    }
    sale
}

/// Los marcadores donde ese jugador tiene puntos y que se pueden cambiar.
pub fn marcadores(host: &dyn ServerHost, j: PlayerRef) -> BTreeMap<String, Numero> {
    let mut sale = BTreeMap::new();
    let _ = host.visit_objectives(&mut |o| {
        if let (Some(nombre), Some(n), false) = (o.name(host), o.score(host, ScoreHolder::Player(j)), del_juego(host, o)) {
            sale.insert(nombre.to_owned(), Numero::entero(n.into()));
        }
        ControlFlow::Continue(())
    });
    sale
}

/// Los que lleva el propio juego (vida, comida…) no se pueden cambiar.
fn del_juego(host: &dyn ServerHost, o: mod_api::ObjectiveRef) -> bool {
    o.criteria(host).is_none_or(|c| ["health", "food", "air", "armor", "xp", "level"].contains(&c))
}

// ---- Leer y sumar ----

/// El número que tiene ahora, si ahí está lo que dice el adaptador.
fn buscar(host: &mut dyn ServerHost, a: &Adaptador, s: &Sitio) -> Option<(Lugar, Numero)> {
    let (lugar, dato) = match &a.de {
        Origen::Bloques(bloques) => {
            let (nivel, pos) = s.lugar.filter(|(l, pos)| l.is_loaded(host, *pos))?;
            let bloque = nivel.block_state(host, pos)?.block().id(host)?;
            if !bloques.iter().any(|b| b == bloque) {
                return None;
            }
            host.block_entity(nivel, pos)?;
            // Lo que ve otro mod (`BlockEntityRef::data`) puede ser de hace un segundo; la orden pregunta al dueño.
            let dato = match orden(host, (nivel, pos), "get", &camino(a)) {
                Some(texto) => Some(Numero::leer(texto.rsplit(": ").next()?)?),
                None => None,
            };
            (Lugar::Bloque((nivel, pos)), dato)
        }
        Origen::Jugador => {
            let j = s.jugador?;
            let (primero, resto) = a.dato.split_first()?;
            let tag = j.persistent_data(host).and_then(|c| resto.iter().try_fold(c.get(&primero.as_str().into())?, |t, n| t.get(n)));
            let dato = match tag {
                Some(t) => Some(numero(t)?),
                None => None,
            };
            (Lugar::Jugador(j), dato)
        }
        Origen::Marcador => {
            let j = s.jugador?;
            let o = host.objective(a.dato.first()?)?;
            (Lugar::Jugador(j), o.score(host, ScoreHolder::Player(j)).map(|n| Numero::entero(n.into())))
        }
    };
    Some((lugar, dato.or_else(|| a.si_falta.map(Numero::entero))?))
}

fn poner(host: &mut dyn ServerHost, a: &Adaptador, lugar: Lugar, n: &Numero) -> bool {
    match (&a.de, lugar) {
        (Origen::Bloques(_), Lugar::Bloque(b)) => orden(host, b, "modify", &format!("{} set value {n}", camino(a))).is_some(),
        (Origen::Jugador, Lugar::Jugador(j)) => {
            let Some((primero, resto)) = a.dato.split_first() else { return false };
            let clave = primero.as_str().into();
            // Se cambia por claves enteras: lo demás que haya dentro se queda como está.
            let hay = j.persistent_data(host).and_then(|c| c.get(&clave)).cloned();
            let mut raiz = hay.unwrap_or_else(|| if resto.is_empty() { Tag::Int(0) } else { Tag::Compound(Compound::new()) });
            let mut t = &mut raiz;
            for (i, nombre) in resto.iter().enumerate() {
                let Tag::Compound(c) = t else { return false };
                let nuevo = || if i + 1 == resto.len() { Tag::Int(0) } else { Tag::Compound(Compound::new()) };
                t = c.entry(nombre.as_str().into()).or_insert_with(nuevo);
            }
            poner_numero(t, n.valor) && j.set_persistent_data_key(host, &clave, Some(&raiz)).is_ok()
        }
        (Origen::Marcador, Lugar::Jugador(j)) => {
            let Some(o) = a.dato.first().and_then(|n| host.objective(n)) else { return false };
            o.set_score(host, ScoreHolder::Player(j), n.valor as i32).is_ok()
        }
        _ => false,
    }
}

pub fn leer(host: &mut dyn ServerHost, nombre: &str, a: &Adaptador, s: &Sitio) -> Option<(i64, Option<i64>)> {
    if guardia().apagados.contains(nombre) {
        return None;
    }
    let (_, dato) = buscar(host, a, s)?;
    Some((dato.valor.floor() as i64, a.max))
}

/// Solo cuenta lo que el dueño de verdad se quedó; [`vigilar`] mira luego que lo conserve.
pub fn sumar(host: &mut dyn ServerHost, nombre: &str, a: &Adaptador, s: &Sitio, n: i64, simular: bool) -> i64 {
    if guardia().apagados.contains(nombre) {
        return 0;
    }
    let Some((lugar, dato)) = buscar(host, a, s) else { return 0 };
    if a.de == Origen::Marcador && a.dato.first().and_then(|n| host.objective(n)).is_none_or(|o| del_juego(host, o)) {
        return 0;
    }
    let hecho = a.cabe(dato.valor.floor() as i64, n);
    let Some(nuevo) = dato.mas(hecho).filter(|_| hecho != 0) else { return 0 };
    if simular {
        return hecho;
    }
    if !poner(host, a, lugar, &nuevo) {
        return 0;
    }
    if buscar(host, a, s).is_none_or(|(_, quedo)| quedo != nuevo) {
        poner(host, a, lugar, &dato);
        return 0;
    }
    guardia().apuntar(nombre, lugar, dato.valor, nuevo.valor);
    hecho
}

// ---- Vigilar ----

type Bloque = (LevelRef, [i32; 3]);

/// De quién es un número.
#[derive(Clone, Copy, PartialEq)]
enum Lugar {
    Bloque(Bloque),
    Jugador(PlayerRef),
}

/// Un cambio recién hecho: lo que había, lo que se puso y lo que se vio un turno después.
struct Cambio {
    nombre: String,
    lugar: Lugar,
    antes: f64,
    puesto: f64,
    visto: Option<f64>,
}

#[derive(Default)]
struct Guardia {
    cambios: Vec<Cambio>,
    /// Veces seguidas que un bloque o un jugador no hizo caso.
    faltas: Vec<(String, Lugar, u8)>,
    apagados: BTreeSet<String>,
}

const FALTAS: u8 = 3;

static GUARDIA: Mutex<Option<Guardia>> = Mutex::new(None);

struct Abierta(MutexGuard<'static, Option<Guardia>>);

impl std::ops::Deref for Abierta {
    type Target = Guardia;
    fn deref(&self) -> &Guardia {
        self.0.as_ref().expect("se llena al abrir")
    }
}

impl std::ops::DerefMut for Abierta {
    fn deref_mut(&mut self) -> &mut Guardia {
        self.0.as_mut().expect("se llena al abrir")
    }
}

fn guardia() -> Abierta {
    let mut g = GUARDIA.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Guardia::default);
    Abierta(g)
}

/// Al recargar se vuelve a dar otra oportunidad.
pub fn olvidar() {
    *GUARDIA.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

impl Guardia {
    /// Varios cambios del mismo dato en un turno cuentan como uno.
    fn apuntar(&mut self, nombre: &str, lugar: Lugar, antes: f64, puesto: f64) {
        match self.cambios.iter_mut().find(|c| c.visto.is_none() && c.nombre == nombre && c.lugar == lugar) {
            Some(c) => c.puesto = puesto,
            None => self.cambios.push(Cambio { nombre: nombre.to_owned(), lugar, antes, puesto, visto: None }),
        }
    }
}

/// Cada turno: si el mod volvió a poner su número varias veces, su adaptador se apaga.
/// Sin esto, sacar de un bloque que no hace caso daría recursos gratis.
pub fn vigilar(host: &mut dyn ServerHost, t: &Todo) {
    let cambios = std::mem::take(&mut guardia().cambios);
    for mut c in cambios {
        let sitio = match c.lugar {
            Lugar::Bloque(b) => Sitio { lugar: Some(b), ..Sitio::default() },
            // Quien se fue no dice nada de si su mod hace caso.
            Lugar::Jugador(j) if !host.players().server_players().contains(&j) => continue,
            Lugar::Jugador(j) => Sitio { jugador: Some(j), ..Sitio::default() },
        };
        let Some(a) = t.cantidades.get(&c.nombre).and_then(|x| x.adaptador.as_ref()) else { continue };
        let Some(ahora) = buscar(host, a, &sitio).map(|(_, dato)| dato.valor) else { continue };
        let Some(visto) = c.visto else {
            c.visto = Some(ahora);
            guardia().cambios.push(c);
            continue;
        };
        let mut g = guardia();
        if !puro::hizo_caso(c.antes, c.puesto, visto, ahora) {
            let i = g.faltas.iter().position(|f| f.0 == c.nombre && f.1 == c.lugar).unwrap_or_else(|| {
                g.faltas.push((c.nombre.clone(), c.lugar, 0));
                g.faltas.len() - 1
            });
            g.faltas[i].2 += 1;
            if g.faltas[i].2 >= FALTAS && g.apagados.insert(c.nombre.clone()) {
                drop(g);
                crate::nucleo::anotar(format!("adaptador {} apagado: su mod no hace caso a los cambios", c.nombre));
            }
        } else {
            g.faltas.retain(|f| f.0 != c.nombre || f.1 != c.lugar);
        }
    }
}
