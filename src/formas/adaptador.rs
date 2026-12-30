//! Adaptadores: un archivo dice en qué dato de un bloque ajeno está una cantidad, y con eso
//! las reglas la usan aunque ese mod no conozca el puente. Se lee y se cambia con la orden
//! `/data`: es lo único de fuera que habla con el mod dueño, que puede llevar sus números en memoria.
use super::{Sitio, Todo, juego, puro};
use mod_api::{LevelRef, ServerHost};
use puro::{Adaptador, Numero};
use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard};

fn camino(a: &Adaptador) -> String {
    // `leer_adaptador` no deja comillas ni barras en los nombres.
    a.dato.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(".")
}

fn orden(host: &mut dyn ServerHost, (nivel, [x, y, z]): Lugar, hace: &str, resto: &str) -> Option<String> {
    let mundo = juego::dimension(host, nivel);
    let r = host.commands().run_command_with_output(&format!("execute in {mundo} run data {hace} block {x} {y} {z} {resto}"));
    r.success.then(|| r.feedback.join("\n"))
}

/// Todos sus datos, como los enseña la orden; `None` si no guarda nada.
pub fn todo_lo_que_guarda(host: &mut dyn ServerHost, lugar: Lugar) -> Option<String> {
    let texto = orden(host, lugar, "get", "")?;
    Some(texto[texto.find('{')?..].to_owned())
}

/// El dato que tiene ahora el bloque, si es de los que dice el adaptador. Lo que ve otro mod
/// (`BlockEntityRef::data`) puede ser de hace un segundo; la orden pregunta al dueño.
fn buscar(host: &mut dyn ServerHost, a: &Adaptador, s: &Sitio) -> Option<(Lugar, Numero)> {
    let (nivel, pos) = s.lugar.filter(|(l, pos)| l.is_loaded(host, *pos))?;
    let bloque = nivel.block_state(host, pos)?.block().id(host)?;
    if !a.bloques.iter().any(|b| b == bloque) {
        return None;
    }
    host.block_entity(nivel, pos)?;
    let dato = match orden(host, (nivel, pos), "get", &camino(a)) {
        Some(texto) => Numero::leer(texto.rsplit(": ").next()?)?,
        None => Numero::entero(a.si_falta?),
    };
    Some(((nivel, pos), dato))
}

pub fn leer(host: &mut dyn ServerHost, nombre: &str, a: &Adaptador, s: &Sitio) -> Option<(i64, Option<i64>)> {
    if guardia().apagados.contains(nombre) {
        return None;
    }
    let (_, dato) = buscar(host, a, s)?;
    Some((dato.valor.floor() as i64, a.max))
}

/// Solo cuenta lo que el bloque de verdad se quedó; [`vigilar`] mira luego que lo conserve.
pub fn sumar(host: &mut dyn ServerHost, nombre: &str, a: &Adaptador, s: &Sitio, n: i64, simular: bool) -> i64 {
    if guardia().apagados.contains(nombre) {
        return 0;
    }
    let Some((lugar, dato)) = buscar(host, a, s) else { return 0 };
    let hecho = a.cabe(dato.valor.floor() as i64, n);
    let Some(nuevo) = dato.mas(hecho).filter(|_| hecho != 0) else { return 0 };
    if simular {
        return hecho;
    }
    let poner = |host: &mut dyn ServerHost, n: &Numero| orden(host, lugar, "modify", &format!("{} set value {n}", camino(a))).is_some();
    if !poner(host, &nuevo) {
        return 0;
    }
    if buscar(host, a, s).is_none_or(|(_, quedo)| quedo != nuevo) {
        poner(host, &dato);
        return 0;
    }
    guardia().apuntar(nombre, lugar, dato.valor, nuevo.valor);
    hecho
}

// ---- Vigilar ----

type Lugar = (LevelRef, [i32; 3]);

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
    /// Veces seguidas que un bloque no hizo caso.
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
        let sitio = Sitio { lugar: Some(c.lugar), ..Sitio::default() };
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
