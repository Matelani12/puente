//! La pantalla del conversor: qué cambia, cuánto hay a cada lado, y hacer conversiones nuevas
//! tocando. Solo enseña lo que manda el servidor y le pide cambios; no decide nada.
use super::{puro, tr};
use crate::formas::panel::{ORDEN, Orden};
use crate::formas::precio;
use crate::jei::textos::con_nombres;
use mod_api::client::widgets::ScreenWidget;
use mod_api::{ClientHost, DrawContext, Identifier, ItemStack, SoundPlay};
use serde_json::{Value, json};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const FILA: f32 = 30.0;
const CABEZA: f32 = 16.0;
const OPCION: f32 = 22.0;
const PIE: f32 = 26.0;
/// Menos que esto es un toque; más, deslizar.
const TOQUE: f32 = 4.0;
/// Lo más que se propone juntar de un objeto cuando un montón no basta.
const MONTONES: i64 = 100_000;
/// Lo que tarda en irse un aviso.
const AVISO: Duration = Duration::from_secs(8);
const GRIS: u32 = 0xFFA0_A0B8;
const BLANCO: u32 = 0xFFFF_FFFF;

struct Abierta {
    vista: Value,
    pedida: Instant,
    /// Lo último que dijo el servidor y desde cuándo.
    aviso: Option<(String, Instant)>,
}

static ABIERTA: Mutex<Option<Abierta>> = Mutex::new(None);

fn abierta() -> MutexGuard<'static, Option<Abierta>> {
    ABIERTA.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn es_esta() -> bool {
    abierta().is_some()
}

/// Llega del servidor: al tocar el bloque, y como respuesta a cada petición.
pub fn llegar(host: &mut dyn ClientHost, texto: &str) {
    let Ok(vista) = serde_json::from_str::<Value>(texto) else { return };
    let abre = vista["abre"] == true;
    {
        let mut a = abierta();
        // Una respuesta que llega tarde no vuelve a abrir la pantalla ni pisa la de otro bloque.
        if !abre && a.as_ref().is_none_or(|a| a.vista["pos"] != vista["pos"]) {
            return;
        }
        let nuevo = vista["aviso"].as_str().filter(|t| !t.is_empty()).map(|t| (t.to_owned(), Instant::now()));
        // Las vistas de cada segundo vienen sin aviso: el de antes se queda un rato.
        let aviso = nuevo.or_else(|| a.take().filter(|_| !abre).and_then(|a| a.aviso));
        *a = Some(Abierta { vista, pedida: Instant::now(), aviso });
    }
    if abre && !host.mod_screen_open(super::YO) {
        cerrar();
    }
}

pub fn cerrar() {
    *abierta() = None;
}

/// Una vez por segundo pide lo que hay ahora.
pub fn turno(host: &mut dyn ClientHost) {
    let toca = {
        let mut a = abierta();
        let Some(a) = a.as_mut().filter(|a| a.pedida.elapsed() >= Duration::from_secs(1)) else { return };
        a.pedida = Instant::now();
        a.vista["pos"].clone()
    };
    if host.mod_screen() == Some(super::YO) {
        pedir(host, json!({"pos": toca, "op": "ver"}));
    } else {
        cerrar();
    }
}

fn pedir(host: &mut dyn ClientHost, orden: Value) {
    if let Some(Err(e)) = ORDEN.get().map(|o| o.send(host, &Orden { texto: orden.to_string() })) {
        log::warn!("puente: conversor: {e:?}");
    }
}

fn nombre_en_el_juego(host: &dyn ClientHost, clase: &str, id: &str) -> Option<String> {
    let clases: &[&str] = if clase == "fluido" { &["block", "fluid", "fluid_type"] } else { &["item", "block"] };
    let id = id.replace(':', ".").replace('/', ".");
    clases.iter().find_map(|c| host.translate(&format!("{c}.{id}")))
}

/// `[id, título]` → el título en el idioma del jugador.
fn titulo(host: &dyn ClientHost, cosa: &Value) -> String {
    con_nombres(cosa[1].as_str().unwrap_or("?"), &|clase, id| nombre_en_el_juego(host, clase, id))
}

/// El dibujo de un objeto o un líquido. Devuelve lo que ocupa.
fn icono(host: &dyn ClientHost, draw: &mut dyn DrawContext, id: &Value, at: [f32; 2]) -> f32 {
    let id = id.as_str().unwrap_or_default();
    if let Some(f) = id.strip_prefix("fluido:") {
        draw.fluid(f, at, 16.0);
        return 20.0;
    }
    let pila = id.strip_prefix("objeto:").and_then(|o| host.item_key(&Identifier::parse(o).ok()?)).and_then(|k| ItemStack::new(k, 1));
    match pila {
        Some(p) if draw.item_stack(&p, at, 16.0) => 20.0,
        _ => 0.0,
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Toque {
    Hecho,
    Nueva,
    Volver,
    Interruptor(String, bool),
    Quitar(u64, String),
    /// Columna y cosa.
    Elegir(usize, String),
    /// Qué número, hacia dónde.
    Paso(usize, bool),
    Crear,
    /// Una sugerencia: qué, por qué y cuánto.
    Usar(String, String, [i64; 2]),
}

#[derive(Default)]
pub struct Panel {
    zona: [f32; 4],
    nueva: bool,
    /// Lo elegido para dar y para recibir.
    elegidas: [Option<String>; 2],
    /// Puesto de cada número en `puro::PASOS`.
    pasos: [usize; 2],
    /// Cuánto bajó cada lista: la de reglas, o las dos columnas.
    bajas: [f32; 2],
    /// Lo que se puede tocar y lo que se puede deslizar, según lo último que se dibujó.
    toques: Vec<([f32; 4], Toque)>,
    listas: Vec<([f32; 4], f32)>,
    /// Dónde empezó, cuánto se movió y qué había debajo entonces: la lista puede cambiar mientras.
    dedo: Option<([f32; 2], f32, Option<Toque>)>,
    /// La regla cuyo «Quitar» ya se tocó una vez.
    segura: Option<String>,
    creando: bool,
}

pub fn panel(zona: [f32; 4]) -> Panel {
    Panel { zona, ..Panel::default() }
}

fn dentro(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

fn corta(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x, y) = (a[0].max(b[0]), a[1].max(b[1]));
    [x, y, (a[0] + a[2]).min(b[0] + b[2]) - x, (a[1] + a[3]).min(b[1] + b[3]) - y]
}

fn boton(draw: &mut dyn DrawContext, r: [f32; 4], texto: &str, fondo: u32, mouse: [f32; 2]) {
    let [x, y, w, h] = r;
    draw.fill(r, if dentro(r, mouse) { BLANCO } else { 0xFF00_0000 });
    draw.fill([x + 1.0, y + 1.0, w - 2.0, h - 2.0], fondo);
    let t = puro::que_quepa(texto, w - 4.0, |t| draw.text_width(t));
    draw.text(&t, [x + (w - draw.text_width(&t)) / 2.0, y + (h - 8.0) / 2.0], BLANCO, true);
}

fn centrado(draw: &mut dyn DrawContext, zona: [f32; 4], texto: &str, y: f32, color: u32) {
    let fuente = Identifier::parse("minecraft:default");
    let lineas = draw.wrap_text(&mod_api::Text::literal(texto.to_owned()), zona[2] - 12.0).unwrap_or_default();
    for (i, l) in lineas.iter().enumerate() {
        let x = zona[0] + (zona[2] - draw.text_width_styled(l)) / 2.0;
        if let Ok(f) = &fuente {
            let _ = draw.text_with_font(f, l, [x, y + i as f32 * 10.0], color, true);
        }
    }
}

const VERDE: u32 = 0xFF2E_7D32;
const ROJO: u32 = 0xFF70_3030;
const PIEDRA: u32 = 0xFF50_5058;

/// Cómo se llama un precio, y su color.
fn como(aprox: bool) -> (&'static str, u32) {
    if aprox { ("puente.conversor.aprox", 0xFFE0_C060) } else { ("puente.conversor.justo", 0xFF80_E080) }
}

/// El cambio justo entre lo elegido a cada lado, y si es aproximado.
fn justo(v: &Value, elegidas: &[Option<String>; 2]) -> Option<([i64; 2], bool)> {
    let c = |i: usize| v[["dan", "reciben"][i]].as_array()?.iter().find(|c| elegidas[i].is_some() && c[0][0].as_str() == elegidas[i].as_deref());
    let (de, a) = (c(0)?, c(1)?);
    let (vale, cuesta, topes) = (de[3].as_f64()?, a[3].as_f64()?, [de[4].as_i64()?, a[4].as_i64()?]);
    // Si no llega con un montón, de varios.
    let l = precio::lote(vale, cuesta, topes).or_else(|| precio::lote(vale, cuesta, topes.map(|t| t.max(MONTONES))))?;
    Some((l, de[5] == true || a[5] == true))
}

impl Panel {
    fn lista(&mut self, i: usize, zona: [f32; 4], filas: usize, alto: f32) -> f32 {
        let tope = (filas as f32 * alto - zona[3]).max(0.0);
        self.listas.push((zona, tope));
        self.bajas[i] = self.bajas[i].clamp(0.0, tope);
        self.bajas[i]
    }

    fn barra(&self, draw: &mut dyn DrawContext, i: usize) {
        let Some(([x, y, w, h], tope)) = self.listas.get(i).copied().filter(|(_, t)| *t > 0.0) else { return };
        let alto = (h * h / (h + tope)).max(12.0);
        draw.fill([x + w - 3.0, y + (h - alto) * self.bajas[i] / tope, 2.0, alto], 0xC0FF_FFFF);
    }

    fn reglas(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, v: &Value, mouse: [f32; 2]) {
        let [x, y, w, h] = self.zona;
        let edita = v["edita"] == true;
        let zona = [x, y, w, h - PIE - 14.0];
        draw.fill(zona, 0x9000_0000);
        let reglas = v["reglas"].as_array().cloned().unwrap_or_default();
        let sugiere = v["sugiere"].as_array().cloned().unwrap_or_default();
        if let Some(e) = v["error"].as_str() {
            centrado(draw, zona, e, y + 20.0, 0xFFFF_9090);
        } else if reglas.is_empty() && sugiere.is_empty() {
            centrado(draw, zona, &tr(host, "puente.conversor.nada"), y + 16.0, BLANCO);
            centrado(draw, zona, &tr(host, if edita { "puente.conversor.nada_crea" } else { "puente.conversor.nada_mira" }), y + 50.0, GRIS);
        }
        let tras_reglas = reglas.len() as f32 * FILA;
        let largo = tras_reglas + if sugiere.is_empty() { 0.0 } else { CABEZA + sugiere.len() as f32 * FILA };
        let baja = self.lista(0, zona, 1, largo);
        let (si, no, quitar, seguro) =
            (tr(host, "puente.menu.si"), tr(host, "puente.menu.no"), tr(host, "puente.conversor.quitar"), tr(host, "puente.conversor.seguro"));
        let mut toques = Vec::new();
        let segura = self.segura.clone();
        let _ = draw.with_scissor(zona, &mut |draw| {
            for (i, r) in reglas.iter().enumerate() {
                let fy = y + i as f32 * FILA - baja;
                if fy + FILA < y || fy > y + zona[3] {
                    continue;
                }
                let clave = r["clave"].as_str().unwrap_or_default().to_owned();
                let puesta = r["estado"] != "apagada";
                let b = [x + w - 52.0, fy + 5.0, 44.0, 20.0];
                boton(draw, b, if puesta { &si } else { &no }, if puesta { VERDE } else { ROJO }, mouse);
                toques.push((corta(b, zona), Toque::Interruptor(clave.clone(), !puesta)));
                let mut hasta = b[0] - 6.0;
                if let Some(n) = r["mia"].as_u64().filter(|_| edita) {
                    let ya = segura.as_deref() == Some(clave.as_str());
                    let q = [hasta - 48.0, fy + 5.0, 48.0, 20.0];
                    boton(draw, q, if ya { &seguro } else { &quitar }, if ya { ROJO } else { PIEDRA }, mouse);
                    toques.push((corta(q, zona), Toque::Quitar(n, clave)));
                    hasta = q[0] - 6.0;
                }
                let mut tx = x + 6.0;
                tx += icono(host, draw, &r["de"][0], [tx, fy + 7.0]);
                tx += icono(host, draw, &r["a"][0], [tx, fy + 7.0]);
                let cambio = format!("{} {} → {} {}", r["da"][0], titulo(host, &r["de"]), r["da"][1], titulo(host, &r["a"]));
                let max = r["max"].as_i64().map(|m| format!("/{m}")).unwrap_or_default();
                let (estado, color) = match r["estado"].as_str() {
                    Some("va") => ("puente.conversor.va", 0xFF80_E080),
                    Some("falta") => ("puente.conversor.falta", 0xFFE0_C060),
                    Some("lleno") => ("puente.conversor.lleno", 0xFFE0_C060),
                    _ => ("puente.conversor.apagada", GRIS),
                };
                let ancho = hasta - tx;
                let t = puro::que_quepa(&cambio, ancho, |t| draw.text_width(t));
                draw.text(&t, [tx, fy + 5.0], if puesta { BLANCO } else { 0xFF90_9090 }, true);
                let cuentas = format!("{} → {}{max} · ", r["hay"], r["tiene"]);
                let t = puro::que_quepa(&cuentas, ancho, |t| draw.text_width(t));
                draw.text(&t, [tx, fy + 17.0], GRIS, false);
                let ya = draw.text_width(&t);
                let t = puro::que_quepa(&tr(host, estado), ancho - ya, |t| draw.text_width(t));
                draw.text(&t, [tx + ya, fy + 17.0], color, false);
                draw.fill([x + 4.0, fy + FILA - 1.0, w - 8.0, 1.0], 0x30FF_FFFF);
            }
            if sugiere.is_empty() {
                return;
            }
            let sy = y + tras_reglas - baja;
            let t = puro::que_quepa(&tr(host, "puente.conversor.sugiere"), w - 12.0, |t| draw.text_width(t));
            draw.text(&t, [x + 6.0, sy + 5.0], 0xFFFF_E080, true);
            for (i, s) in sugiere.iter().enumerate() {
                let fy = sy + CABEZA + i as f32 * FILA;
                if fy + FILA < y || fy > y + zona[3] {
                    continue;
                }
                let b = [x + w - 52.0, fy + 5.0, 44.0, 20.0];
                boton(draw, b, &tr(host, "puente.conversor.usar"), VERDE, mouse);
                if let (Some(de), Some(a), Some(g), Some(d)) = (s["de"][0].as_str(), s["a"][0].as_str(), s["da"][0].as_i64(), s["da"][1].as_i64()) {
                    toques.push((corta(b, zona), Toque::Usar(de.to_owned(), a.to_owned(), [g, d])));
                }
                let mut tx = x + 6.0;
                tx += icono(host, draw, &s["de"][0], [tx, fy + 7.0]);
                tx += icono(host, draw, &s["a"][0], [tx, fy + 7.0]);
                let ancho = b[0] - 6.0 - tx;
                let cambio = format!("{} {} → {} {}", s["da"][0], titulo(host, &s["de"]), s["da"][1], titulo(host, &s["a"]));
                let t = puro::que_quepa(&cambio, ancho, |t| draw.text_width(t));
                draw.text(&t, [tx, fy + 5.0], BLANCO, true);
                let (dice, color) = como(s["aprox"] == true);
                let t = puro::que_quepa(&tr(host, dice), ancho, |t| draw.text_width(t));
                draw.text(&t, [tx, fy + 17.0], color, false);
            }
        });
        self.toques.extend(toques);
        self.barra(draw, 0);
        let mitad = (w - 6.0) / 2.0;
        let pie = y + h - 20.0;
        if edita {
            let r = [x, pie, mitad, 20.0];
            boton(draw, r, &tr(host, "puente.conversor.nueva"), VERDE, mouse);
            self.toques.push((r, Toque::Nueva));
        }
        let r = if edita { [x + mitad + 6.0, pie, mitad, 20.0] } else { [x + w / 4.0, pie, w / 2.0, 20.0] };
        boton(draw, r, &tr(host, "gui.done"), PIEDRA, mouse);
        self.toques.push((r, Toque::Hecho));
    }

    fn nueva(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, v: &Value, mouse: [f32; 2]) {
        let [x, y, w, h] = self.zona;
        let mitad = (w - 6.0) / 2.0;
        let pie = y + h - 20.0;
        let numeros = pie - PIE - 12.0;
        for (i, (lista, cabeza, vacia)) in
            [("dan", "puente.conversor.da", "puente.conversor.da_vacio"), ("reciben", "puente.conversor.recibe", "puente.conversor.recibe_vacio")].into_iter().enumerate()
        {
            let cx = x + i as f32 * (mitad + 6.0);
            let t = puro::que_quepa(&tr(host, cabeza), mitad, |t| draw.text_width(t));
            draw.text(&t, [cx + 2.0, y], BLANCO, true);
            let zona = [cx, y + 11.0, mitad, numeros - y - 15.0];
            draw.fill(zona, 0x9000_0000);
            // Una cosa no se cambia por sí misma.
            let otra = self.elegidas[1 - i].clone();
            let cosas: Vec<Value> = v[lista].as_array().into_iter().flatten().filter(|c| c[0][0].as_str() != otra.as_deref()).cloned().collect();
            if cosas.is_empty() {
                centrado(draw, zona, &tr(host, vacia), y + 18.0, GRIS);
            }
            let baja = self.lista(i, zona, cosas.len(), OPCION);
            let elegida = self.elegidas[i].clone();
            let mut toques = Vec::new();
            let _ = draw.with_scissor(zona, &mut |draw| {
                for (n, c) in cosas.iter().enumerate() {
                    let fy = zona[1] + n as f32 * OPCION - baja;
                    if fy + OPCION < zona[1] || fy > zona[1] + zona[3] {
                        continue;
                    }
                    let fila = [cx, fy, mitad, OPCION - 1.0];
                    let id = c[0][0].as_str().unwrap_or_default();
                    if elegida.as_deref() == Some(id) {
                        draw.fill(fila, VERDE);
                    } else if dentro(fila, mouse) && dentro(zona, mouse) {
                        draw.fill(fila, 0x30FF_FFFF);
                    }
                    let tx = cx + 4.0 + icono(host, draw, &c[0][0], [cx + 4.0, fy + 2.0]);
                    let hay = c[2].as_i64().map_or_else(|| c[1].to_string(), |m| format!("{}/{m}", c[1]));
                    let derecha = cx + mitad - 7.0 - draw.text_width(&hay);
                    let t = puro::que_quepa(&titulo(host, &c[0]), derecha - tx - 4.0, |t| draw.text_width(t));
                    draw.text(&t, [tx, fy + 7.0], BLANCO, true);
                    draw.text(&hay, [derecha, fy + 7.0], GRIS, false);
                    toques.push((corta(fila, zona), Toque::Elegir(i, id.to_owned())));
                }
            });
            self.toques.extend(toques);
            self.barra(draw, i);
            // Los dos números: − 10 +
            draw.fill([cx, numeros, mitad, 20.0], 0xC000_0000);
            for (sube, bx, signo) in [(false, cx, "−"), (true, cx + mitad - 34.0, "+")] {
                let r = [bx, numeros, 34.0, 20.0];
                boton(draw, r, signo, PIEDRA, mouse);
                self.toques.push((r, Toque::Paso(i, sube)));
            }
            let n = puro::PASOS[self.pasos[i]].to_string();
            draw.text(&n, [cx + (mitad - draw.text_width(&n)) / 2.0, numeros + 6.0], BLANCO, true);
        }
        let nombre = |i: usize| {
            let c = v[["dan", "reciben"][i]].as_array()?.iter().find(|c| c[0][0].as_str().is_some() && c[0][0].as_str() == self.elegidas[i].as_deref())?;
            Some(titulo(host, &c[0]))
        };
        let da = self.pasos.map(|p| puro::PASOS[p]);
        let (es_justo, color) = match justo(v, &self.elegidas) {
            None => (format!(" · {}", tr(host, "puente.conversor.sin_precio")), 0xFFE0_C060),
            Some((l, aprox)) if l == da => (format!(" · {}", tr(host, como(aprox).0)), como(aprox).1),
            Some(_) => (String::new(), BLANCO),
        };
        let (listo, dice) = match (nombre(0), nombre(1)) {
            (Some(de), Some(a)) => (true, format!("{} {de} → {} {a}{es_justo}", da[0], da[1])),
            _ => (false, tr(host, "puente.conversor.elige")),
        };
        let t = puro::que_quepa(&dice, w, |t| draw.text_width(t));
        draw.text(&t, [x + (w - draw.text_width(&t)) / 2.0, numeros + 25.0], if listo { color } else { GRIS }, true);
        let r = [x, pie, mitad, 20.0];
        boton(draw, r, &tr(host, "puente.conversor.crear"), if listo { VERDE } else { 0xFF30_3034 }, mouse);
        if listo {
            self.toques.push((r, Toque::Crear));
        }
        let r = [x + mitad + 6.0, pie, mitad, 20.0];
        boton(draw, r, &tr(host, "gui.back"), PIEDRA, mouse);
        self.toques.push((r, Toque::Volver));
    }

    fn hacer(&mut self, host: &mut dyn ClientHost, que: Toque) {
        let pos = abierta().as_ref().map(|a| a.vista["pos"].clone()).unwrap_or_default();
        let segura = self.segura.take();
        match que {
            Toque::Hecho => host.mod_screen_close(super::YO),
            Toque::Nueva => {
                *self = Panel { zona: self.zona, nueva: true, ..Panel::default() };
            }
            Toque::Volver => {
                *self = Panel { zona: self.zona, ..Panel::default() };
            }
            Toque::Interruptor(clave, si) => pedir(host, json!({"pos": pos, "op": "pon", "clave": clave, "si": si})),
            // Se borra para todos: hay que tocar dos veces.
            Toque::Quitar(n, clave) if segura.as_ref() == Some(&clave) => pedir(host, json!({"pos": pos, "op": "quita", "mia": n, "clave": clave})),
            Toque::Quitar(_, clave) => self.segura = Some(clave),
            Toque::Elegir(i, id) => {
                self.elegidas[i] = Some(id);
                // Con las dos elegidas, los números empiezan en el precio justo.
                if self.elegidas.iter().all(Option::is_some) {
                    let l = abierta().as_ref().and_then(|a| justo(&a.vista, &self.elegidas)).map_or([1, 1], |(l, _)| l);
                    self.pasos = l.map(|n| puro::PASOS.iter().position(|p| *p == n).unwrap_or(0));
                }
            }
            Toque::Usar(de, a, da) => {
                // Ya está pedida: que no se pueda tocar otra vez.
                if let Some(x) = abierta().as_mut().and_then(|x| x.vista["sugiere"].as_array_mut()) {
                    x.retain(|s| s["de"][0] != de.as_str() || s["a"][0] != a.as_str());
                }
                pedir(host, json!({"pos": pos, "op": "crea", "de": de, "a": a, "da": da}));
            }
            Toque::Paso(i, true) => self.pasos[i] = (self.pasos[i] + 1).min(puro::PASOS.len() - 1),
            Toque::Paso(i, false) => self.pasos[i] = self.pasos[i].saturating_sub(1),
            Toque::Crear => {
                let da = self.pasos.map(|p| puro::PASOS[p]);
                self.creando = true;
                // La respuesta del intento anterior no vale para este.
                if let Some(a) = abierta().as_mut() {
                    a.vista["creada"] = Value::Null;
                }
                pedir(host, json!({"pos": pos, "op": "crea", "de": self.elegidas[0], "a": self.elegidas[1], "da": da}));
            }
        }
    }

    fn mover(&mut self, donde: [f32; 2], cuanto: f32) {
        if let Some((i, (_, tope))) = self.listas.iter().enumerate().find(|(_, (z, _))| dentro(*z, donde)) {
            self.bajas[i] = (self.bajas[i] + cuanto).clamp(0.0, *tope);
        }
    }
}

impl ScreenWidget for Panel {
    fn bounds(&self) -> [f32; 4] {
        self.zona
    }

    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2], _: bool, _: bool, _: f32) {
        let [ancho, alto] = draw.size();
        draw.fill([0.0, 0.0, ancho, alto], 0xB010_1018);
        let Some((v, aviso)) = abierta().as_ref().map(|a| {
            let aviso = a.aviso.as_ref().filter(|(_, desde)| desde.elapsed() < AVISO).map(|(t, _)| t.clone());
            (a.vista.clone(), aviso)
        }) else {
            return;
        };
        // Creada: se vuelve a la lista, donde ya sale. Con un fallo se queda para corregirlo.
        if self.creando && v["creada"].is_boolean() {
            self.creando = false;
            if v["creada"] == true {
                *self = Panel { zona: self.zona, ..Panel::default() };
            }
        }
        self.toques.clear();
        self.listas.clear();
        let arriba = tr(host, if self.nueva { "puente.conversor.nueva" } else { "block.puente.conversor" });
        let (abajo, color) = aviso.map_or_else(|| (tr(host, "puente.conversor.ayuda"), GRIS), |t| (t, 0xFFFF_E080));
        for (t, y, color) in [(arriba, 6.0, BLANCO), (abajo, 18.0, color)] {
            let t = puro::que_quepa(&t, ancho - 8.0, |t| draw.text_width(t));
            draw.text(&t, [(ancho - draw.text_width(&t)) / 2.0, y], color, true);
        }
        if self.nueva { self.nueva(host, draw, &v, mouse) } else { self.reglas(host, draw, &v, mouse) }
    }

    fn mouse_clicked(&mut self, _: &mut dyn ClientHost, mouse: [f32; 2], button: i32, _: u32, _: bool) -> bool {
        let debajo = self.toques.iter().find(|(r, _)| dentro(*r, mouse)).map(|(_, t)| t.clone());
        self.dedo = (button == 0).then_some((mouse, 0.0, debajo));
        button == 0
    }

    fn mouse_dragged(&mut self, _: &mut dyn ClientHost, _: [f32; 2], _: i32, delta: [f32; 2], _: u32) -> bool {
        let Some((donde, movido, _)) = &mut self.dedo else { return false };
        *movido += delta[0].abs() + delta[1].abs();
        let donde = *donde;
        if *movido > TOQUE {
            self.mover(donde, -delta[1]);
        }
        true
    }

    fn mouse_released(&mut self, host: &mut dyn ClientHost, _: [f32; 2], _: i32, _: u32) -> bool {
        let Some((_, movido, debajo)) = self.dedo.take() else { return false };
        if movido <= TOQUE
            && let Some(que) = debajo
        {
            host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25), 0);
            self.hacer(host, que);
        }
        true
    }

    fn mouse_scrolled(&mut self, _: &mut dyn ClientHost, mouse: [f32; 2], scroll: [f64; 2], _: u32) -> bool {
        self.mover(mouse, -scroll[1] as f32 * OPCION);
        true
    }
}
