//! La pantalla de conectar datos: los números del bloque que miras y los tuyos, cuáles cambiaron, y
//! ponerles nombre y máximo tocando. Solo enseña lo que manda el servidor y le pide cambios; no
//! decide nada. No es un widget: vive dentro de la del menú.
use super::tactil::{BLANCO, GRIS, PIEDRA, ROJO, Tactil, VERDE, boton, cabecera, centrado, corta, en_su_idioma, parrafo};
use super::{puro, tr};
use crate::formas::conectar::{ORDEN, Orden};
use crate::formas::puro::TOPE;
use mod_api::{ClientHost, DrawContext};
use serde_json::{Value, json};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const FILA: f32 = 28.0;
/// Los nombres van en columnas.
const COLUMNAS: usize = 3;
const NOMBRE: f32 = 23.0;
const PIE: f32 = 26.0;
/// Lo que tarda en irse un aviso.
const AVISO: Duration = Duration::from_secs(8);
const AMARILLO: u32 = 0xFFFF_E080;
const CLARO: u32 = 0xFF80_E080;
/// Si nada dice el tope, se propone al menos esto.
const AL_MENOS: i64 = 100;

struct Abierta {
    vista: Value,
    pedida: Instant,
    aviso: Option<(String, Instant)>,
}

static ABIERTA: Mutex<Option<Abierta>> = Mutex::new(None);
/// Lo que se está eligiendo. Vive fuera de la pantalla: girar el teléfono la hace de nuevo.
static PANEL: Mutex<Option<Panel>> = Mutex::new(None);

fn abierta() -> MutexGuard<'static, Option<Abierta>> {
    ABIERTA.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn es_esta() -> bool {
    abierta().is_some()
}

pub fn cerrar() {
    *abierta() = None;
    *PANEL.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn con_panel<T>(zona: [f32; 4], hace: impl FnOnce(&mut Panel) -> T) -> T {
    let mut guardado = PANEL.lock().unwrap_or_else(|e| e.into_inner());
    let p = guardado.get_or_insert_with(Panel::default);
    p.zona = zona;
    hace(p)
}

/// Desde el menú. `false` si el servidor no lleva un puente que lo entienda.
pub fn pedir_abrir(host: &mut dyn ClientHost) -> bool {
    pedir(host, json!({"op": "abre"}))
}

/// Llega del servidor: al pedirla, y como respuesta a cada petición.
pub fn llegar(host: &mut dyn ClientHost, texto: &str) {
    let Ok(mut vista) = serde_json::from_str::<Value>(texto) else { return };
    let abre = vista["abre"] == true;
    // Con otra delante no se abre encima.
    if (!abre && !es_esta()) || super::conversor::es_esta() || super::jugador::es_esta() {
        return;
    }
    {
        let mut a = abierta();
        let antes = a.as_ref().filter(|_| !abre).map(|a| a.vista["creada"].clone());
        let nuevo = vista["aviso"].as_str().filter(|t| !t.is_empty()).map(|t| (t.to_owned(), Instant::now()));
        let aviso = nuevo.or_else(|| a.take().filter(|_| !abre).and_then(|a| a.aviso));
        // La respuesta a «crea» no se pierde si llega otra vista antes de dibujar.
        if let Some(creada) = antes.filter(|_| vista["creada"].is_null()) {
            vista["creada"] = creada;
        }
        *a = Some(Abierta { vista, pedida: Instant::now(), aviso });
    }
    // Si ya está delante el menú del puente, él mismo la enseña.
    if abre && !host.mod_screen_open(super::YO) {
        cerrar();
    }
}

/// Una vez por segundo pide lo que hay ahora.
pub fn turno(host: &mut dyn ClientHost) {
    {
        let mut a = abierta();
        let Some(a) = a.as_mut().filter(|a| a.pedida.elapsed() >= Duration::from_secs(1)) else { return };
        a.pedida = Instant::now();
    }
    if host.mod_screen() == Some(super::YO) {
        pedir(host, json!({"op": "ver"}));
    } else {
        cerrar();
    }
}

fn pedir(host: &mut dyn ClientHost, orden: Value) -> bool {
    match ORDEN.get().map(|o| o.send(host, &Orden { texto: orden.to_string() })) {
        Some(Ok(_)) => true,
        otro => {
            log::warn!("puente: conectar: {otro:?}");
            false
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Toque {
    Hecho,
    /// La fila del dato, como llegó.
    Conectar(Value),
    Quitar(String),
    Volver,
    Nombre(String),
    Maximo(bool),
    /// Con máximo ↔ sin él.
    ConMaximo,
    Crear,
}

/// El dato al que se le está poniendo nombre.
struct Eligiendo {
    dato: Value,
    /// El bloque que se miraba: si cambia mientras tanto, ya no vale.
    bloque: Value,
    nombre: String,
    max: i64,
    con_max: bool,
}

#[derive(Default)]
pub struct Panel {
    zona: [f32; 4],
    elige: Option<Eligiendo>,
    tactil: Tactil<Toque>,
    /// Por dónde iba la lista de datos antes de elegir.
    bajada: f32,
    /// El que ya se tocó una vez en «Quitar».
    seguro: Option<String>,
    creando: bool,
}

/// El siguiente número redondo; más allá de los de siempre, el doble o la mitad.
fn paso(n: i64, sube: bool) -> i64 {
    let ultimo = puro::PASOS[puro::PASOS.len() - 1];
    let otro = if sube { puro::PASOS.iter().find(|p| **p > n) } else { puro::PASOS.iter().rfind(|p| **p < n) };
    match otro {
        Some(_) if !sube && n > ultimo => (n / 2).max(ultimo),
        Some(p) => *p,
        None if sube => n.saturating_mul(2).min(TOPE),
        None => n,
    }
}

/// Lo que se ve en cada fila de la lista.
enum Fila<'a> {
    Cabeza(String),
    Nota(String),
    Dato(&'a Value),
    Mio(&'a Value),
}

fn lista<'a>(v: &'a Value, c: &str) -> &'a [Value] {
    v[c].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn t<'a>(v: &'a Value, c: &str) -> &'a str {
    v[c].as_str().unwrap_or_default()
}

fn filas<'a>(host: &dyn ClientHost, v: &'a Value) -> Vec<Fila<'a>> {
    let mut sale = Vec::new();
    let datos = |del_bloque: bool| lista(v, "datos").iter().filter(move |d| (d["de"] == "bloque") == del_bloque).map(Fila::Dato);
    let grupo = |sale: &mut Vec<Fila<'a>>, cabeza: String, del_bloque: bool, nada: &str| {
        sale.push(Fila::Cabeza(cabeza));
        let antes = sale.len();
        sale.extend(datos(del_bloque));
        if sale.len() == antes {
            sale.push(Fila::Nota(tr(host, nada)));
        }
    };
    match v["bloque"][1].as_str() {
        Some(b) => grupo(&mut sale, tr(host, "puente.conectar.bloque").replace("%s", &en_su_idioma(host, b)), true, "puente.conectar.bloque_nada"),
        None => grupo(&mut sale, tr(host, "puente.conectar.sin_bloque"), true, "puente.conectar.mira"),
    }
    grupo(&mut sale, tr(host, "puente.conectar.tuyos"), false, "puente.conectar.tuyos_nada");
    let mios = lista(v, "mios");
    if !mios.is_empty() || v["mal"].is_string() {
        sale.push(Fila::Cabeza(tr(host, "puente.conectar.puestos")));
        sale.extend(v["mal"].as_str().map(|e| Fila::Nota(e.to_owned())));
        sale.extend(mios.iter().map(Fila::Mio));
    }
    sale
}

impl Panel {
    fn datos(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, v: &Value, mouse: [f32; 2]) {
        let [x, y, w, h] = self.zona;
        let zona = [x, y, w, h - PIE];
        draw.fill(zona, 0x9000_0000);
        let filas = if let Some(e) = v["error"].as_str() {
            centrado(draw, zona, e, y + 16.0, 0xFFFF_9090);
            Vec::new()
        } else {
            filas(host, v)
        };
        let baja = self.tactil.lista(0, zona, filas.len(), FILA);
        let [conecta, quitar, seguro, antes] = ["puente.conectar.conecta", "puente.conversor.quitar", "puente.conversor.seguro", "puente.conectar.antes"].map(|c| tr(host, c));
        let (mut toques, ya_tocado) = (Vec::new(), &self.seguro);
        let _ = draw.with_scissor(zona, &mut |draw| {
            for (i, f) in filas.iter().enumerate() {
                let fy = y + i as f32 * FILA - baja;
                if fy + FILA < y || fy > y + zona[3] {
                    continue;
                }
                let dos = |draw: &mut dyn DrawContext, hasta: f32, arriba: &str, abajo: &str, color: u32| {
                    let ancho = hasta - x - 10.0;
                    let corto = |draw: &mut dyn DrawContext, t: &str| puro::que_quepa(t, ancho, |t| draw.text_width(t));
                    let (arriba, abajo) = (corto(draw, arriba), corto(draw, abajo));
                    draw.text(&arriba, [x + 6.0, fy + 5.0], color, true);
                    draw.text(&abajo, [x + 6.0, fy + 16.0], GRIS, false);
                };
                match f {
                    Fila::Cabeza(texto) => {
                        draw.fill([x, fy, w, FILA - 1.0], 0xA020_3048);
                        let texto = puro::que_quepa(texto, w - 12.0, |t| draw.text_width(t));
                        draw.text(&texto, [x + 6.0, fy + 10.0], 0xFF90_D0FF, true);
                    }
                    Fila::Nota(texto) => parrafo(draw, [x + 6.0, fy + 4.0, w - 12.0, 0.0], texto, 2, GRIS, false),
                    Fila::Dato(d) => {
                        let mut hasta = x + w - 8.0;
                        if let Some(ya) = d["ya"].as_str() {
                            let ya = format!("= {}", puro::que_quepa(ya, 80.0, |t| draw.text_width(t)));
                            hasta -= draw.text_width(&ya);
                            draw.text(&ya, [hasta, fy + 10.0], CLARO, true);
                        } else {
                            let b = [hasta - 58.0, fy + 4.0, 58.0, 20.0];
                            boton(draw, b, &conecta, VERDE, mouse);
                            // Tocar en cualquier parte de la fila vale.
                            toques.push((corta([x, fy, w - 6.0, FILA], zona), Toque::Conectar((*d).clone())));
                            hasta = b[0];
                        }
                        let cambio = d["antes"].as_str().map(|a| antes.replace("%s", a));
                        let vale = t(d, "vale");
                        let ancho = draw.text_width(vale).max(cambio.as_ref().map_or(0.0, |c| draw.text_width(c)));
                        hasta -= ancho + 8.0;
                        let color = if cambio.is_some() { AMARILLO } else { BLANCO };
                        draw.text(vale, [hasta + ancho - draw.text_width(vale), fy + if cambio.is_some() { 5.0 } else { 10.0 }], color, true);
                        if let Some(c) = &cambio {
                            draw.text(c, [hasta + ancho - draw.text_width(c), fy + 16.0], AMARILLO, false);
                        }
                        dos(draw, hasta, t(d, "nombre"), t(d, "dato"), color);
                    }
                    Fila::Mio(m) => {
                        let nombre = t(m, "nombre");
                        let ya = ya_tocado.as_deref() == Some(nombre);
                        let b = [x + w - 66.0, fy + 4.0, 58.0, 20.0];
                        boton(draw, b, if ya { &seguro } else { &quitar }, if ya { ROJO } else { PIEDRA }, mouse);
                        toques.push((corta(b, zona), Toque::Quitar(nombre.to_owned())));
                        let hay = m["hay"].as_i64().map(|n| format!(": {n}")).unwrap_or_default();
                        let de = m["de"].as_str().map(|b| format!(" · {}", en_su_idioma(host, b))).unwrap_or_default();
                        dos(draw, b[0], &format!("{}{hay}", t(m, "titulo")), &format!("{}{de}", t(m, "dato")), CLARO);
                    }
                }
                draw.fill([x + 4.0, fy + FILA - 1.0, w - 8.0, 1.0], 0x30FF_FFFF);
            }
        });
        self.tactil.toques.extend(toques);
        self.tactil.barra(draw, 0);
        self.tactil.boton(draw, [x + w / 4.0, y + h - 20.0, w / 2.0, 20.0], &tr(host, "gui.done"), PIEDRA, mouse, Toque::Hecho);
    }

    fn eligiendo(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, v: &Value, mouse: [f32; 2]) {
        let Some(e) = &self.elige else { return };
        let [x, y, w, h] = self.zona;
        let pie = y + h - 20.0;
        let maximo = pie - 46.0;
        // Primero el nombre que trae el dato; luego los de siempre.
        let suyo = t(&e.dato, "nombre");
        let mut nombres = vec![(suyo, suyo)];
        nombres.extend(lista(v, "nombres").iter().filter_map(|n| Some((n[0].as_str()?, n[1].as_str()?))).filter(|(_, se_ve)| *se_ve != suyo));
        let zona = [x, y, w, maximo - y - 4.0];
        draw.fill(zona, 0x9000_0000);
        let baja = self.tactil.lista(0, zona, nombres.len().div_ceil(COLUMNAS), NOMBRE);
        let ancho = (w - 8.0) / COLUMNAS as f32;
        let mut toques = Vec::new();
        let _ = draw.with_scissor(zona, &mut |draw| {
            for (i, (nombre, se_ve)) in nombres.iter().enumerate() {
                let b = [x + 3.0 + (i % COLUMNAS) as f32 * ancho, y + 2.0 + (i / COLUMNAS) as f32 * NOMBRE - baja, ancho - 3.0, 20.0];
                if b[1] + b[3] < zona[1] || b[1] > zona[1] + zona[3] {
                    continue;
                }
                boton(draw, b, se_ve, if e.nombre == *nombre { VERDE } else { PIEDRA }, mouse);
                toques.push((corta(b, zona), Toque::Nombre((*nombre).to_owned())));
            }
        });
        let max = if e.con_max { tr(host, "puente.conectar.maximo").replace("%s", &e.max.to_string()) } else { tr(host, "puente.conectar.sin_maximo") };
        let nombre = nombres.iter().find(|(n, _)| *n == e.nombre).map_or(e.nombre.as_str(), |(_, se_ve)| se_ve);
        let dice = if e.con_max { "puente.conectar.sera" } else { "puente.conectar.sera_sin" };
        // El nombre va lo último: lo pone un mod y podría llevar otro «%».
        let dice = tr(host, dice).replace("%2$s", &e.max.to_string()).replace("%1$s", nombre);
        let color = if e.con_max { CLARO } else { AMARILLO };
        self.tactil.toques.extend(toques);
        self.tactil.barra(draw, 0);
        self.tactil.boton(draw, [x, maximo, 40.0, 20.0], "−", PIEDRA, mouse, Toque::Maximo(false));
        self.tactil.boton(draw, [x + 43.0, maximo, w - 86.0, 20.0], &max, PIEDRA, mouse, Toque::ConMaximo);
        self.tactil.boton(draw, [x + w - 40.0, maximo, 40.0, 20.0], "+", PIEDRA, mouse, Toque::Maximo(true));
        parrafo(draw, [x, maximo + 23.0, w, 0.0], &dice, 2, color, true);
        let mitad = (w - 6.0) / 2.0;
        self.tactil.boton(draw, [x, pie, mitad, 20.0], &tr(host, "puente.conectar.conecta"), VERDE, mouse, Toque::Crear);
        self.tactil.boton(draw, [x + mitad + 6.0, pie, mitad, 20.0], &tr(host, "gui.back"), PIEDRA, mouse, Toque::Volver);
    }

    fn volver(&mut self) {
        self.elige = None;
        self.tactil.bajas[0] = self.bajada;
    }

    /// `true` si hay que cerrar la pantalla.
    fn hacer(&mut self, host: &mut dyn ClientHost, que: Toque) -> bool {
        let seguro = self.seguro.take();
        match que {
            Toque::Hecho => return true,
            Toque::Volver => self.volver(),
            Toque::Conectar(dato) => {
                // Con sitio para más: un tope igual a lo que ya hay no dejaría sumar.
                let hay = dato["hay"].as_i64().unwrap_or(0).max(AL_MENOS - 1);
                let max = dato["max"].as_i64().unwrap_or_else(|| paso(hay, true));
                let bloque = abierta().as_ref().map(|a| a.vista["bloque"][0].clone()).unwrap_or_default();
                self.elige = Some(Eligiendo { nombre: t(&dato, "nombre").to_owned(), dato, bloque, max, con_max: true });
                self.bajada = std::mem::take(&mut self.tactil.bajas[0]);
            }
            // Las reglas que lo usan dejan de ir: hay que tocar dos veces.
            Toque::Quitar(nombre) if seguro.as_ref() == Some(&nombre) => _ = pedir(host, json!({"op": "quita", "nombre": nombre})),
            Toque::Quitar(nombre) => self.seguro = Some(nombre),
            Toque::Crear => {
                let Some(e) = &self.elige else { return false };
                self.creando = true;
                // La respuesta del intento anterior no vale para este.
                if let Some(a) = abierta().as_mut() {
                    a.vista["creada"] = Value::Null;
                }
                let max = e.con_max.then_some(e.max);
                pedir(host, json!({"op": "crea", "de": e.dato["de"], "dato": e.dato["dato"], "bloque": e.bloque, "nombre": e.nombre, "max": max}));
            }
            Toque::Nombre(_) | Toque::Maximo(_) | Toque::ConMaximo => {
                let Some(e) = &mut self.elige else { return false };
                match que {
                    Toque::Nombre(n) => e.nombre = n,
                    Toque::ConMaximo => e.con_max = !e.con_max,
                    Toque::Maximo(sube) => {
                        e.max = if e.con_max { paso(e.max, sube) } else { e.max };
                        e.con_max = true;
                    }
                    _ => {}
                }
            }
        }
        false
    }

    pub fn pintar(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
        let Some((v, aviso)) = abierta().as_ref().map(|a| {
            let aviso = a.aviso.as_ref().filter(|(_, desde)| desde.elapsed() < AVISO).map(|(t, _)| t.clone());
            (a.vista.clone(), aviso)
        }) else {
            return;
        };
        // Hecho: se vuelve a la lista, donde ya sale. Con un fallo se queda para corregirlo.
        if self.creando && v["creada"].is_boolean() {
            self.creando = false;
            if v["creada"] == true {
                self.volver();
            }
        }
        self.tactil.limpiar();
        let (arriba, abajo) = match &self.elige {
            Some(e) => (tr(host, "puente.conectar.que_es").replace("%s", t(&e.dato, "dato")), "puente.conectar.ponle"),
            None => (tr(host, "puente.conectar.titulo"), "puente.conectar.ayuda"),
        };
        let (abajo, color) = aviso.map_or_else(|| (tr(host, abajo), GRIS), |t| (t, AMARILLO));
        cabecera(draw, &arriba, &abajo, color);
        if self.elige.is_some() { self.eligiendo(host, draw, &v, mouse) } else { self.datos(host, draw, &v, mouse) }
    }

    pub fn pulsar(&mut self, mouse: [f32; 2], button: i32) -> bool {
        self.tactil.pulsar(mouse, button)
    }

    pub fn arrastrar(&mut self, delta: [f32; 2]) -> bool {
        self.tactil.arrastrar(delta)
    }

    /// Si era suyo, y si hay que cerrar.
    pub fn soltar(&mut self, host: &mut dyn ClientHost) -> (bool, bool) {
        let (mio, que) = self.tactil.soltar(host);
        (mio, que.is_some_and(|que| self.hacer(host, que)))
    }

    pub fn rueda(&mut self, mouse: [f32; 2], scroll: f64) -> bool {
        self.tactil.rueda(mouse, scroll)
    }
}
