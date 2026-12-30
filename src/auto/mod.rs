//! Conexión automática: al abrir el mundo y en cada `/reload` lee ids, etiquetas y
//! recetas de todos y suma las etiquetas comunes que faltan (ver CONTRATO.md).
pub mod puro;

use crate::menu::puro::{Parejas, mod_de, unir};
use crate::nucleo::puro::Excepciones;
use serde_json::{Value, json};
use mod_api::{AddServerReloadListenersEvent, FileToIdConverter, Identifier, PackType, ReloadResourceError, ServerHost, ServerReloadContext, ServerReloadListener};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

pub const ETIQUETAS: &str = "puente:etiquetas";
const POLVOS: &str = "puente:polvos";
const CALCULADAS: &str = "puente:recetas_calculadas";
/// Las recetas propias: nunca sirven de prueba en la carga siguiente.
const PREFIJO: &str = "puente:calculada/";
const FAMILIA: &str = "puente:familia";
const RECETA: &str = "puente:receta";
const MAQUINA: &str = "puente:maquina";

#[derive(Default)]
struct Visto {
    resultado: puro::Resultado,
    recetas: BTreeMap<String, Value>,
    objetos: BTreeSet<String>,
    etiquetas: puro::Etiquetas,
    apagado: bool,
    calculadas: Vec<puro::Calculada>,
    notas: BTreeSet<String>,
    ms: u128,
}

static VISTO: Mutex<Option<Visto>> = Mutex::new(None);

fn visto() -> MutexGuard<'static, Option<Visto>> {
    VISTO.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn parar() {
    *visto() = None;
}

// Al pedir los archivos (`data_pack_files`), la lectura normal del juego aún ve la
// carga anterior: un datapack del mundo nuevo saldría una recarga tarde. Los lectores
// de recarga sí ven la carga nueva (una copia por nombre, la que gana).
pub type Nuevos = Mutex<BTreeMap<String, Vec<u8>>>;
static RECETAS_NUEVAS: Nuevos = Mutex::new(BTreeMap::new());
static ETIQUETAS_NUEVAS: Nuevos = Mutex::new(BTreeMap::new());

/// Microsegundos que los lectores gastaron en esta carga; cuentan en el tiempo dicho.
static US_LEYENDO: AtomicU64 = AtomicU64::new(0);

struct Lector(&'static Nuevos);

impl ServerReloadListener for Lector {
    fn prepare(&self, context: &ServerReloadContext) -> Result<Box<dyn FnOnce() + Send + 'static>, ReloadResourceError> {
        let inicio = Instant::now();
        let leidos = context.list().filter_map(|id| Some((id.to_string(), context.read(id)?.to_vec()))).collect();
        // Se guarda ya aquí: `data_pack_files` se pide antes de aplicar.
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = leidos;
        US_LEYENDO.fetch_add(inicio.elapsed().as_micros() as u64, Ordering::Relaxed);
        Ok(Box::new(|| {}))
    }
}

pub fn escuchar_recargas(event: &mut AddServerReloadListenersEvent<'_>) {
    for (nombre, carpeta, destino) in [
        ("puente:recetas", "recipe", &RECETAS_NUEVAS),
        ("puente:etiquetas", "tags/item", &ETIQUETAS_NUEVAS),
        ("puente:reglas", crate::formas::CARPETA, &crate::formas::REGLAS_NUEVAS),
        ("puente:adaptadores", crate::formas::CARPETA_ADAPTADORES, &crate::formas::ADAPTADORES_NUEVOS),
    ] {
        let (Ok(id), Ok(convertidor)) = (Identifier::parse(nombre), FileToIdConverter::json(carpeta)) else { continue };
        if let Err(error) = event.listeners.add_listener(id, convertidor, Arc::new(Lector(destino))) {
            log::warn!("puente: no se pudo leer {carpeta} al recargar: {error:?}");
        }
    }
}

pub fn nuevos(de: &Nuevos) -> BTreeMap<String, Vec<u8>> {
    de.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Los dos sitios de las excepciones; el segundo se edita desde Archivos en el teléfono.
pub fn archivos_de_excepciones(host: &dyn ServerHost) -> Vec<PathBuf> {
    sitios_de_excepciones(host.config_dir(), &host.instance_dir()).into()
}

pub fn sitios_de_excepciones(config: &Path, instancia: &Path) -> [PathBuf; 2] {
    [config.join("puente").join("excepciones.json"), instancia.join("sunrise-mods").join("puente-excepciones.json")]
}

/// Qué mods comparten materiales, o recetas que el puente calculó.
pub fn parejas() -> Parejas {
    let mut p = Parejas::new();
    let v = visto();
    let Some(v) = v.as_ref() else { return p };
    let mut juntos: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (etiqueta, dentro) in v.etiquetas.iter().filter(|(t, _)| puro::es_comun(t)) {
        juntos.entry(etiqueta).or_default().extend(dentro.iter().map(|o| mod_de(o)));
    }
    for c in &v.resultado.conexiones {
        juntos.entry(&c.etiqueta).or_default().insert(mod_de(&c.objeto));
    }
    for mods in juntos.into_values() {
        unir(&mut p, mods);
    }
    for c in &v.calculadas {
        let tipo = c.receta["type"].as_str().map_or("", mod_de);
        // `puente:mod/cosa…`: lo que se nombra dentro de la receta dice de quién es.
        let mut cosas = BTreeSet::new();
        nombrados(&c.receta, &mut cosas);
        unir(&mut p, cosas.into_iter().map(mod_de).chain([tipo]));
    }
    p
}

pub fn mods_con_objetos() -> BTreeSet<String> {
    visto().as_ref().map(|v| v.objetos.iter().map(|o| mod_de(o).to_owned()).collect()).unwrap_or_default()
}

fn nombrados<'a>(v: &'a Value, sale: &mut BTreeSet<&'a str>) {
    match v {
        Value::String(s) if !s.starts_with('#') => {
            sale.insert(s);
        }
        Value::Array(a) => a.iter().for_each(|x| nombrados(x, sale)),
        Value::Object(o) => o.values().for_each(|x| nombrados(x, sale)),
        _ => {}
    }
}

/// `ns:tags/item/a/b.json` → `ns:a/b`.
fn sin_carpeta(archivo: &Identifier, carpeta: &str) -> Option<String> {
    let texto = archivo.to_string();
    let (ns, ruta) = texto.split_once(':')?;
    Some(format!("{ns}:{}", ruta.strip_prefix(carpeta)?.strip_prefix('/')?.strip_suffix(".json")?))
}

/// Las etiquetas comunes del propio juego. Starling las lleva en su código, sin archivo, y no
/// las enseña antes de cargar: van aquí, por debajo de todas (las rehace `herramientas/comunes.py`).
fn del_juego(registro: &str) -> BTreeMap<String, Vec<u8>> {
    let todas: Value = serde_json::from_str(include_str!("comunes.json")).unwrap_or_default();
    todas[registro].as_object().into_iter().flatten().map(|(t, v)| (t.clone(), json!({"values": v}).to_string().into_bytes())).collect()
}

fn etiquetas(host: &dyn ServerHost, registro: &str) -> puro::Etiquetas {
    let carpeta = format!("tags/{registro}");
    let mut copias = BTreeMap::new();
    for archivo in host.list_resources(PackType::ServerData, &carpeta, ".json") {
        if let Some(nombre) = sin_carpeta(&archivo, &carpeta) {
            copias.insert(nombre, host.resource_stack(PackType::ServerData, &archivo));
        }
    }
    if registro == "item" {
        // Lo nuevo va encima, si no estaba ya.
        for (nombre, copia) in nuevos(&ETIQUETAS_NUEVAS) {
            let todas: &mut Vec<Vec<u8>> = copias.entry(nombre).or_default();
            if !todas.contains(&copia) {
                todas.push(copia);
            }
        }
    }
    for (nombre, copia) in del_juego(registro) {
        copias.entry(nombre).or_default().insert(0, copia);
    }
    puro::resolver_etiquetas(&copias)
}

/// Las etiquetas de bloques `c:` y las que ellas nombran: solo hacen falta para
/// completar las madres, y leerlas todas cuesta tiempo en cada carga.
fn etiquetas_comunes_de_bloques(host: &dyn ServerHost) -> puro::Etiquetas {
    let carpeta = "tags/block";
    let archivos: BTreeMap<String, Identifier> = host
        .list_resources(PackType::ServerData, carpeta, ".json")
        .into_iter()
        .filter_map(|a| Some((sin_carpeta(&a, carpeta)?, a)))
        .collect();
    let mut base = del_juego("block");
    let mut faltan: Vec<String> = archivos.keys().chain(base.keys()).filter(|n| n.starts_with("c:")).cloned().collect();
    let mut copias = BTreeMap::new();
    while let Some(nombre) = faltan.pop() {
        if copias.contains_key(&nombre) {
            continue;
        }
        let mut pila: Vec<Vec<u8>> = base.remove(&nombre).into_iter().collect();
        if let Some(archivo) = archivos.get(&nombre) {
            pila.extend(host.resource_stack(PackType::ServerData, archivo));
        }
        if pila.is_empty() {
            continue;
        }
        faltan.extend(pila.iter().flat_map(|c| puro::nombradas(c)));
        copias.insert(nombre, pila);
    }
    puro::resolver_etiquetas(&copias)
}

/// Las recetas que ganan. Las que no son JSON se saltan.
fn recetas(host: &dyn ServerHost) -> (BTreeMap<String, Value>, usize) {
    let mut crudas = nuevos(&RECETAS_NUEVAS);
    if crudas.is_empty() {
        // El lector no llegó a correr: lo que el juego tenga a mano.
        for archivo in host.list_resources(PackType::ServerData, "recipe", ".json") {
            let Some(id) = sin_carpeta(&archivo, "recipe") else { continue };
            if let Ok(Some(mut lector)) = host.open_resource(PackType::ServerData, &archivo) {
                let mut bytes = Vec::new();
                if std::io::Read::read_to_end(&mut lector, &mut bytes).is_ok() {
                    crudas.insert(id, bytes);
                }
            }
        }
    }
    crudas.retain(|id, _| !id.starts_with(PREFIJO));
    let total = crudas.len();
    let leidas: BTreeMap<String, Value> =
        crudas.into_iter().filter_map(|(id, b)| Some((id, serde_json::from_slice(&b).ok()?))).collect();
    let rotas = total - leidas.len();
    (leidas, rotas)
}

/// Calcula las conexiones y devuelve los archivos de etiquetas que hay que sumar.
pub fn calcular(host: &dyn ServerHost) -> Vec<(String, Vec<u8>)> {
    let inicio = Instant::now();
    let mut exc = Excepciones::default();
    for archivo in archivos_de_excepciones(host) {
        if let Ok(texto) = std::fs::read_to_string(&archivo)
            && let Err(error) = exc.sumar(&texto)
        {
            log::warn!("puente: {}: {error}", archivo.display());
        }
    }
    if exc.apaga_tipo(ETIQUETAS) {
        log::info!("puente: conexión automática apagada por las excepciones");
        *visto() = Some(Visto { apagado: true, ..Visto::default() });
        informar_en_archivo(host);
        return Vec::new();
    }
    let objetos: BTreeSet<String> = host.item_keys().into_iter().filter_map(|k| Some(k.id(host)?.to_string())).collect();
    let bloques: BTreeSet<String> = host.block_keys().into_iter().filter_map(|k| Some(k.id(host)?.to_string())).collect();
    let de_objetos = etiquetas(host, "item");
    let (todas, rotas) = recetas(host);
    let pruebas: Vec<puro::Receta> = todas.values().filter_map(puro::leer_receta).collect();
    let (mods, etiquetas_fuera, objetos_fuera) = exc.apagados();
    let apagado = puro::Apagado { mods, etiquetas: etiquetas_fuera, objetos: objetos_fuera };
    let de_bloques = etiquetas_comunes_de_bloques(host);
    let mundo = puro::Mundo {
        objetos: &objetos,
        bloques: &bloques,
        etiquetas: &de_objetos,
        recetas: &pruebas,
        crudas: &todas,
        etiquetas_de_bloques: &de_bloques,
        polvos: !exc.apaga_tipo(POLVOS),
    };
    let resultado = puro::analizar(&mundo, &apagado);
    let mut archivos = puro::archivos(&resultado);
    let (mut calculadas, mut notas) = (Vec::new(), BTreeSet::new());
    if !exc.apaga_tipo(CALCULADAS) {
        let mut juntas = de_objetos.clone();
        for c in &resultado.conexiones {
            juntas.entry(c.etiqueta.clone()).or_default().insert(c.objeto.clone());
        }
        (calculadas, notas) = puro::Calculo {
            crudas: &todas,
            objetos: &objetos,
            etiquetas: &juntas,
            preferencia: exc.preferencia(),
            apagado: &apagado,
        }
        .calcular();
        archivos.extend(calculadas.iter().map(|c| (format!("recipe/{}", c.id), c.receta.to_string())));
    }
    let ms = (inicio.elapsed().as_micros() + u128::from(US_LEYENDO.swap(0, Ordering::Relaxed))) / 1000;
    log::info!(
        "puente: conexión automática: {} objetos etiquetados, {} recetas calculadas, {} etiquetas madre, {} dudosos sin tocar, {} archivos, en {ms} ms ({} objetos, {} recetas, {} ilegibles)",
        resultado.conexiones.len(),
        calculadas.len(),
        resultado.padres.len(),
        resultado.descartados.len(),
        archivos.len(),
        objetos.len(),
        todas.len(),
        rotas,
    );
    *visto() = Some(Visto { resultado, recetas: todas, objetos, etiquetas: de_objetos, apagado: false, calculadas, notas, ms });
    informar_en_archivo(host);
    archivos.into_iter().map(|(ruta, texto)| (ruta, texto.into_bytes())).collect()
}

/// Los tipos de receta que tienen alguna calculada.
pub fn tipos_calculados() -> BTreeSet<String> {
    let v = visto();
    v.iter().flat_map(|v| &v.calculadas).filter_map(|c| c.receta["type"].as_str().map(str::to_owned)).collect()
}

fn linea(c: &puro::Conexion) -> String {
    format!("{} → {} ({})", c.objeto, c.etiqueta, c.motivo)
}

fn linea_de_receta(c: &puro::Calculada) -> String {
    format!("{} ({})", c.id, c.motivo)
}

/// En qué idioma está el informe.
static EN_INGLES: AtomicBool = AtomicBool::new(false);

/// El informe se escribe antes de que entre nadie: si quien entra habla otro idioma, se rehace.
pub fn informe_en(host: &dyn ServerHost, en: bool) {
    if EN_INGLES.swap(en, Ordering::Relaxed) != en {
        informar_en_archivo(host);
    }
}

/// El informe completo, en un archivo que se puede abrir desde el teléfono.
fn informar_en_archivo(host: &dyn ServerHost) {
    let en = EN_INGLES.load(Ordering::Relaxed);
    let Some(texto) = visto().as_ref().map(|v| {
        let mut t = resumen_de(v).join("\n");
        t.push_str("\n\nEtiquetas añadidas:\n");
        v.resultado.conexiones.iter().for_each(|c| t.push_str(&format!("{}\n", linea(c))));
        t.push_str("\nEtiquetas madre completadas:\n");
        v.resultado.padres.iter().for_each(|(reg, madre, hija)| t.push_str(&format!("{hija} → {madre} ({reg})\n")));
        t.push_str("\nRecetas calculadas:\n");
        v.calculadas.iter().for_each(|c| t.push_str(&format!("{}\n", linea_de_receta(c))));
        t.push_str("\nRecetas que no se calcularon:\n");
        v.notas.iter().for_each(|n| t.push_str(&format!("{n}\n")));
        t.push_str("\nSin tocar:\n");
        v.resultado.descartados.iter().for_each(|(o, r)| t.push_str(&format!("{o}: {r}\n")));
        t
    }) else {
        return;
    };
    let carpeta = host.instance_dir().join("sunrise-mods");
    let _ = std::fs::create_dir_all(&carpeta);
    let texto: Vec<String> = texto.lines().map(|l| crate::idioma::decir(en, l)).collect();
    let texto = texto.join("\n") + "\n";
    if let Err(error) = std::fs::write(carpeta.join("puente-conexiones.txt"), texto) {
        log::warn!("puente: no se pudo escribir el informe: {error}");
    }
}

fn resumen_de(v: &Visto) -> Vec<String> {
    if v.apagado {
        return vec!["Conexión automática: apagada".to_owned()];
    }
    let mods: BTreeSet<&str> = v.resultado.conexiones.iter().map(|c| puro::espacio(&c.objeto)).collect();
    vec![
        format!(
            "Conexión automática: {} de {}; {} dudosos sin tocar ({} ms)",
            contar(v.resultado.conexiones.len(), "objeto", "objetos"),
            contar(mods.len(), "mod", "mods"),
            v.resultado.descartados.len(),
            v.ms
        ),
        format!("Recetas calculadas: {}; etiquetas madre: {}", v.calculadas.len(), v.resultado.padres.len()),
        "Detalle: /puente auto · /puente porque <objeto>".to_owned(),
    ]
}

fn contar(n: usize, uno: &str, varios: &str) -> String {
    format!("{n} {}", if n == 1 { uno } else { varios })
}

/// `/puente porque` sin nada detrás.
pub fn ayuda_de_porque() -> Vec<String> {
    vec!["Uso: /puente porque <parte del id>. Ejemplo: /puente porque dust".to_owned()]
}

/// Las líneas cortas para `/puente`.
pub fn resumen() -> Vec<String> {
    visto().as_ref().map(resumen_de).unwrap_or_default()
}

/// `/puente auto`: cada conexión; el archivo tiene la lista entera.
pub fn lista() -> Vec<String> {
    const TOPE: usize = 40;
    let guard = visto();
    let Some(v) = guard.as_ref() else { return vec!["Aún no hay datos.".to_owned()] };
    let todas = &v.resultado.conexiones;
    let mut lineas: Vec<String> = todas.iter().take(TOPE).map(linea).collect();
    if todas.len() > TOPE {
        lineas.push(format!("… y {} más en sunrise-mods/puente-conexiones.txt", todas.len() - TOPE));
    }
    lineas.extend(v.calculadas.iter().take(TOPE).map(linea_de_receta));
    lineas.extend(resumen_de(v));
    lineas
}

/// `/puente porque <texto>`: el motivo de los objetos cuyo id lleve ese texto.
pub fn porque(texto: &str) -> Vec<String> {
    let texto = texto.trim();
    let guard = visto();
    let Some(v) = guard.as_ref() else { return vec!["Aún no hay datos.".to_owned()] };
    let mut lineas: Vec<String> = v.resultado.conexiones.iter().filter(|c| c.objeto.contains(texto)).map(linea).collect();
    lineas.extend(v.resultado.descartados.iter().filter(|(o, _)| o.contains(texto)).map(|(o, r)| format!("{o}: sin tocar, {r}")));
    lineas.extend(v.calculadas.iter().filter(|c| c.motivo.contains(texto) || c.id.contains(texto)).map(linea_de_receta));
    lineas.extend(v.notas.iter().filter(|n| n.contains(texto)).cloned());
    if lineas.is_empty() {
        lineas.push(format!("Nada añadido ni descartado con «{texto}»: ya venía etiquetado o su nombre no dice qué es."));
    }
    lineas.truncate(20);
    lineas
}

/// Las recetas de mesa y horno que se entienden del todo, con sus etiquetas abiertas.
pub fn recetas_que_se_entienden() -> Vec<crate::formas::puro::Receta> {
    let guard = visto();
    let Some(v) = guard.as_ref() else { return Vec::new() };
    let abrir = |ingrediente: BTreeSet<String>| -> BTreeSet<String> {
        ingrediente
            .into_iter()
            .flat_map(|o| match o.strip_prefix('#') {
                Some(t) => v.etiquetas.get(t).cloned().unwrap_or_default(),
                None => [o].into(),
            })
            .collect()
    };
    v.recetas
        .values()
        .filter_map(puro::leer_coste)
        .map(|r| crate::formas::puro::Receta {
            entradas: r.entradas.into_iter().map(|(i, n)| (abrir(i), i64::from(n))).collect(),
            salida: r.salida,
            cantidad: i64::from(r.cantidad),
        })
        .collect()
}

/// Todas las recetas que se entienden, también las de máquinas de otros mods.
pub fn procesos() -> Vec<puro::Proceso> {
    let guard = visto();
    let Some(v) = guard.as_ref() else { return Vec::new() };
    let abrir = |opciones: BTreeSet<String>| -> BTreeSet<String> {
        opciones
            .into_iter()
            .flat_map(|o| match o.strip_prefix('#') {
                Some(t) => v.etiquetas.get(t).into_iter().flatten().map(|o| format!("objeto:{o}")).collect(),
                None => vec![o],
            })
            .collect()
    };
    let mut todos: Vec<puro::Proceso> = v.recetas.values().filter_map(puro::leer_proceso).collect();
    for p in &mut todos {
        for (opciones, _) in &mut p.entradas {
            *opciones = abrir(std::mem::take(opciones));
        }
    }
    todos
}

/// Las menas y los materiales en bruto: por su etiqueta común o por la familia que les tocó.
pub fn crudos() -> BTreeSet<String> {
    let guard = visto();
    let Some(v) = guard.as_ref() else { return BTreeSet::new() };
    let etiquetados = ["c:ores", "c:raw_materials"].into_iter().filter_map(|t| v.etiquetas.get(t)).flatten();
    let de_familia = v.resultado.familias.values().flat_map(|f| [puro::Forma::Mena, puro::Forma::Bruto].into_iter().filter_map(|x| f.get(&x)));
    etiquetados.chain(de_familia.flat_map(|o| o.keys())).cloned().collect()
}

/// Los crudos, y los lingotes de los metales que salen de una mena.
pub fn minerales() -> BTreeSet<String> {
    let mut todos = crudos();
    let guard = visto();
    for f in guard.iter().flat_map(|v| v.resultado.familias.values()) {
        if f.contains_key(&puro::Forma::Mena) || f.contains_key(&puro::Forma::Bruto) {
            todos.extend(f.get(&puro::Forma::Lingote).into_iter().flat_map(|o| o.keys().cloned()));
        }
    }
    todos
}

/// Lo que se anuncia como datos del puente, además de lo de otros módulos.
pub const TIPOS: [&str; 3] = [FAMILIA, RECETA, MAQUINA];

pub fn datos(tipo: &str) -> Option<Vec<Value>> {
    let guard = visto();
    let v = guard.as_ref();
    let entradas = match tipo {
        FAMILIA => v.map_or_else(Vec::new, |v| {
            v.resultado
                .familias
                .iter()
                .map(|(material, formas)| {
                    let (mut por_forma, mut senales) = (serde_json::Map::new(), serde_json::Map::new());
                    for (forma, objetos) in formas {
                        por_forma.insert(forma.nombre().to_owned(), json!(objetos.keys().collect::<Vec<_>>()));
                        objetos.iter().for_each(|(o, s)| {
                            senales.insert(o.clone(), json!(s));
                        });
                    }
                    json!({"id": material, "valor": {"formas": por_forma, "senales": senales}})
                })
                .collect()
        }),
        RECETA => v.map_or_else(Vec::new, |v| {
            v.recetas.iter().filter_map(|(id, r)| Some(json!({"id": id, "valor": puro::normalizar(r)?}))).collect()
        }),
        MAQUINA => v.map_or_else(Vec::new, |v| {
            let mut tipos: BTreeMap<String, usize> = BTreeMap::new();
            for t in v.recetas.values().filter_map(puro::normalizar).filter_map(|r| r["tipo"].as_str().map(str::to_owned)) {
                *tipos.entry(t).or_default() += 1;
            }
            tipos
                .into_iter()
                .filter_map(|(tipo, n)| {
                    let (estacion, senal) = puro::estacion(&tipo, &v.objetos)?;
                    Some(json!({"id": tipo, "valor": {"estacion": estacion, "recetas": n, "senal": senal}}))
                })
                .collect()
        }),
        _ => return None,
    };
    Some(entradas)
}
