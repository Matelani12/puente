//! Conexión automática, parte pura: con los ids registrados, los archivos de
//! etiquetas y las recetas decide qué etiqueta común le falta a cada objeto.
//! El nombre solo PROPONE; otra señal tiene que CONFIRMAR. No usa la API del juego.
//! No nombra ningún mod ni ningún material concreto.
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Forma {
    Lingote,
    Pepita,
    Bloque,
    Bruto,
    BloqueBruto,
    Mena,
    Polvo,
    Placa,
    Vara,
    Gema,
    Tablon,
    Tronco,
}

impl Forma {
    /// Nombre corto, igual al de las categorías comunes.
    pub fn nombre(self) -> &'static str {
        match self {
            Forma::Lingote => "ingot",
            Forma::Pepita => "nugget",
            Forma::Bloque => "storage_block",
            Forma::Bruto => "raw_material",
            Forma::BloqueBruto => "raw_block",
            Forma::Mena => "ore",
            Forma::Polvo => "dust",
            Forma::Placa => "plate",
            Forma::Vara => "rod",
            Forma::Gema => "gem",
            Forma::Tablon => "planks",
            Forma::Tronco => "log",
        }
    }

    /// Carpeta de la etiqueta común; vacía en las de madera.
    fn carpeta(self) -> &'static str {
        match self {
            Forma::Lingote => "ingots",
            Forma::Pepita => "nuggets",
            Forma::Bloque | Forma::BloqueBruto => "storage_blocks",
            Forma::Bruto => "raw_materials",
            Forma::Mena => "ores",
            Forma::Polvo => "dusts",
            Forma::Placa => "plates",
            Forma::Vara => "rods",
            Forma::Gema => "gems",
            Forma::Tablon | Forma::Tronco => "",
        }
    }

    fn necesita_bloque(self) -> bool {
        matches!(self, Forma::Bloque | Forma::BloqueBruto | Forma::Mena | Forma::Tablon | Forma::Tronco)
    }

    fn material_de(self, material: &str) -> String {
        if self == Forma::BloqueBruto { format!("raw_{material}") } else { material.to_owned() }
    }
}

pub fn espacio(id: &str) -> &str {
    id.split_once(':').map_or("minecraft", |(a, _)| a)
}

fn ruta(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, b)| b)
}

fn completo(id: &str) -> String {
    if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") }
}

/// Lo que el nombre propone: (forma, material). Error si dice dos cosas.
pub fn proponer(id: &str) -> Result<Option<(Forma, String)>, &'static str> {
    let nombre = ruta(id).rsplit('/').next().unwrap_or_default();
    // Palabras que comparten final con una forma y son otra cosa.
    if nombre.ends_with("_pressure_plate") {
        return Ok(None);
    }
    let uno = |forma, m: &str| if m.is_empty() { Ok(None) } else { Ok(Some((forma, m.to_owned()))) };
    let entre = |a: &str, b: &str| nombre.strip_prefix(a).and_then(|n| n.strip_suffix(b)).filter(|m| !m.is_empty());
    if let Some(m) = entre("raw_", "_block").or_else(|| nombre.strip_prefix("block_of_raw_")) {
        return uno(Forma::BloqueBruto, m);
    }
    if let Some(m) = nombre.strip_prefix("block_of_") {
        return uno(Forma::Bloque, m);
    }
    for capa in ["deepslate_", "nether_", "end_"] {
        if let Some(m) = entre(capa, "_ore") {
            return uno(Forma::Mena, m);
        }
    }
    if let Some(m) = entre("stripped_", "_log").or_else(|| entre("stripped_", "_wood")) {
        return uno(Forma::Tronco, m);
    }
    const PARES: [(&str, Forma); 12] = [
        ("block", Forma::Bloque),
        ("ore", Forma::Mena),
        ("ingot", Forma::Lingote),
        ("nugget", Forma::Pepita),
        ("dust", Forma::Polvo),
        ("plate", Forma::Placa),
        ("rod", Forma::Vara),
        ("gem", Forma::Gema),
        ("planks", Forma::Tablon),
        ("log", Forma::Tronco),
        ("wood", Forma::Tronco),
        ("raw", Forma::Bruto),
    ];
    let sufijo = PARES.iter().find_map(|(p, f)| {
        nombre.strip_suffix(p).and_then(|n| n.strip_suffix('_')).filter(|m| !m.is_empty()).map(|m| (*f, m))
    });
    let prefijo = PARES.iter().filter(|(p, _)| *p != "wood").find_map(|(p, f)| {
        nombre.strip_prefix(p).and_then(|n| n.strip_prefix('_')).filter(|m| !m.is_empty()).map(|m| (*f, m))
    });
    match (prefijo, sufijo) {
        (Some((a, _)), Some((b, _))) if a != b => Err("el nombre dice dos cosas"),
        (_, Some((f, m))) | (Some((f, m)), None) => uno(f, m),
        (None, None) => Ok(None),
    }
}

/// Un ingrediente: ids de objeto y etiquetas (con `#`) que valen.
pub type Ingrediente = BTreeSet<String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    Mesa,
    Horno,
}

/// Una receta que sirve como prueba: de mesa o de horno, sin azar.
#[derive(Clone, Debug, PartialEq)]
pub struct Receta {
    pub clase: Clase,
    pub entradas: Vec<(Ingrediente, u32)>,
    pub salida: String,
    pub cantidad: u32,
}

fn ingrediente(v: &Value) -> Option<Ingrediente> {
    let uno = |v: &Value| -> Option<String> {
        match v {
            Value::String(s) if s.starts_with('#') => Some(format!("#{}", completo(&s[1..]))),
            Value::String(s) => Some(completo(s)),
            Value::Object(o) => o
                .get("item")
                .or_else(|| o.get("id"))
                .and_then(Value::as_str)
                .map(completo)
                .or_else(|| o.get("tag").and_then(Value::as_str).map(|t| format!("#{}", completo(t)))),
            _ => None,
        }
    };
    let todos: Option<Ingrediente> = match v {
        Value::Array(a) => a.iter().map(uno).collect(),
        otro => uno(otro).map(|x| BTreeSet::from([x])),
    };
    todos.filter(|s| !s.is_empty())
}

fn con_azar(v: &Value) -> bool {
    match v {
        Value::Object(o) => o
            .iter()
            .any(|(k, v)| matches!(k.as_str(), "chance" | "probability" | "weight") || con_azar(v)),
        Value::Array(a) => a.iter().any(con_azar),
        _ => false,
    }
}

fn condicionada(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.keys().any(|k| k.ends_with("conditions")))
}

fn tipo_de(v: &Value) -> Option<String> {
    v.get("type").and_then(Value::as_str).map(completo)
}

/// Solo las recetas que se entienden del todo sirven de prueba.
pub fn leer_receta(v: &Value) -> Option<Receta> {
    if con_azar(v) || condicionada(v) {
        return None;
    }
    let tipo = tipo_de(v)?;
    let resultado = v.get("result")?;
    let (salida, cantidad) = match resultado {
        Value::String(s) => (completo(s), 1),
        Value::Object(o) => (
            completo(o.get("id").or_else(|| o.get("item"))?.as_str()?),
            match o.get("count") {
                Some(n) => u32::try_from(n.as_u64()?).ok().filter(|n| *n > 0)?,
                None => 1,
            },
        ),
        _ => return None,
    };
    let mut entradas: Vec<(Ingrediente, u32)> = Vec::new();
    let mut sumar = |i: Ingrediente, n: u32| match entradas.iter_mut().find(|(x, _)| *x == i) {
        Some((_, total)) => *total += n,
        None => entradas.push((i, n)),
    };
    let clase = match tipo.as_str() {
        "minecraft:crafting_shapeless" => {
            for i in v.get("ingredients")?.as_array()? {
                sumar(ingrediente(i)?, 1);
            }
            Clase::Mesa
        }
        "minecraft:crafting_shaped" => {
            let claves = v.get("key")?.as_object()?;
            for fila in v.get("pattern")?.as_array()? {
                for c in fila.as_str()?.chars().filter(|c| *c != ' ') {
                    sumar(ingrediente(claves.get(c.to_string().as_str())?)?, 1);
                }
            }
            Clase::Mesa
        }
        "minecraft:smelting" | "minecraft:blasting" => {
            sumar(ingrediente(v.get("ingredient")?)?, 1);
            Clase::Horno
        }
        _ => return None,
    };
    (!entradas.is_empty()).then_some(Receta { clase, entradas, salida, cantidad })
}

/// Como `leer_receta`, y además las de una cosa por otra que solo sirven para saber qué cuesta algo:
/// el cortapiedras saca más losas de un bloque que la mesa.
pub fn leer_coste(v: &Value) -> Option<Receta> {
    match tipo_de(v)?.as_str() {
        "minecraft:stonecutting" | "minecraft:smoking" | "minecraft:campfire_cooking" => {
            let mut v = v.clone();
            v["type"] = Value::from("minecraft:smelting");
            leer_receta(&v)
        }
        _ => leer_receta(v),
    }
}

/// Lo que entra y lo que sale de media en una receta de cualquier máquina. Los ids llevan delante
/// `objeto:` o `fluido:` (en mb); una etiqueta, `#`.
#[derive(Clone, Debug, PartialEq)]
pub struct Proceso {
    pub entradas: Vec<(BTreeSet<String>, f64)>,
    pub salidas: Vec<(String, f64)>,
}

/// Campos con un número que no es algo que se gaste (o que, si se gasta, no cambia el precio).
fn no_cuesta(campo: &str) -> bool {
    ["time", "tick", "duration", "experience", "xp", "tier", "speed", "heat", "temperature", "energy", "power", "stress", "rpm", "width", "height"]
        .iter()
        .any(|x| campo.contains(x))
}

/// Una cosa que entra: opciones y cuánto.
fn entra(v: &Value) -> Option<(BTreeSet<String>, f64)> {
    if let Some(o) = v.as_object() {
        let n = |c: &str| o.get(c).map(|n| n.as_f64().filter(|n| *n > 0.0));
        if let Some(f) = o.get("fluid") {
            return Some(([format!("fluido:{}", completo(f.as_str()?))].into(), n("amount").unwrap_or(Some(1000.0))?));
        }
        let cuantos = n("count").unwrap_or(Some(1.0))?;
        if let Some(dentro) = o.get("ingredient") {
            let (opciones, m) = entra(dentro)?;
            return Some((opciones, m * cuantos));
        }
        // Una etiqueta de líquidos, o una forma que no se conoce.
        if o.contains_key("amount") || con_azar(v) {
            return None;
        }
        return Some((ingrediente(v)?.into_iter().map(de_objeto).collect(), cuantos));
    }
    Some((ingrediente(v)?.into_iter().map(de_objeto).collect(), 1.0))
}

fn de_objeto(id: String) -> String {
    if id.starts_with('#') { id } else { format!("objeto:{id}") }
}

fn sale(v: &Value) -> Option<(String, f64)> {
    let Some(o) = v.as_object() else { return Some((format!("objeto:{}", completo(v.as_str()?)), 1.0)) };
    let numero = |c: &str| o.get(c).map(Value::as_f64);
    if o.contains_key("weight") || o.contains_key("tag") {
        return None;
    }
    let suerte = numero("chance").or_else(|| numero("probability")).unwrap_or(Some(1.0))?;
    let (id, n) = if let Some(f) = o.get("fluid") {
        (format!("fluido:{}", completo(f.as_str()?)), numero("amount").unwrap_or(Some(1000.0))?)
    } else {
        let id = completo(o.get("id").or_else(|| o.get("item"))?.as_str()?);
        match (numero("count"), numero("amount")) {
            (None, Some(mb)) => (format!("fluido:{id}"), mb?),
            (n, _) => (format!("objeto:{id}"), n.unwrap_or(Some(1.0))?),
        }
    };
    (n > 0.0 && suerte > 0.0).then_some((id, n * suerte))
}

/// `None` si algo no se entiende o si gasta algo que no se sabe valorar (maná, esencias…): un
/// precio a medias sería peor que ninguno.
pub fn leer_proceso(v: &Value) -> Option<Proceso> {
    if condicionada(v) {
        return None;
    }
    if let Some(r) = leer_coste(v) {
        let entradas = r.entradas.into_iter().map(|(i, n)| (i.into_iter().map(de_objeto).collect(), f64::from(n))).collect();
        return Some(Proceso { entradas, salidas: vec![(de_objeto(r.salida), f64::from(r.cantidad))] });
    }
    let (mut entradas, mut salidas) = (Vec::new(), Vec::new());
    for (campo, x) in v.as_object()? {
        match (campo.as_str(), x) {
            // En plural, un hueco cada uno; en singular, una lista son opciones.
            ("ingredients" | "inputs", Value::Array(a)) => {
                for i in a {
                    entradas.push(entra(i)?);
                }
            }
            ("ingredient" | "ingredients" | "input" | "inputs", uno) => entradas.push(entra(uno)?),
            ("result" | "results" | "output" | "outputs", Value::Array(a)) => {
                for s in a {
                    salidas.push(sale(s)?);
                }
            }
            ("result" | "results" | "output" | "outputs", uno) => salidas.push(sale(uno)?),
            ("key", claves) => {
                let patron = v.get("pattern")?.as_array()?;
                for (c, i) in claves.as_object()? {
                    let n = patron.iter().filter_map(Value::as_str).flat_map(str::chars).filter(|x| c.starts_with(*x)).count();
                    let (opciones, m) = entra(i)?;
                    entradas.push((opciones, m * n as f64));
                }
            }
            ("pattern" | "type", _) | (_, Value::Bool(_) | Value::Null) => {}
            // Un id donde no se espera puede ser algo que se gasta.
            (_, Value::String(s)) if !s.contains(':') && !s.starts_with('#') => {}
            (otro, Value::Number(_)) if no_cuesta(otro) => {}
            _ => return None,
        }
    }
    // La herramienta que se usa sin gastarse va la última.
    if v["keep_held_item"] == true && entradas.len() > 1 {
        entradas.pop();
    }
    (!entradas.is_empty() && !salidas.is_empty()).then_some(Proceso { entradas, salidas })
}

/// Etiquetas resueltas: nombre → objetos.
pub type Etiquetas = BTreeMap<String, BTreeSet<String>>;

/// Junta las copias de cada archivo de etiqueta (de menor a mayor prioridad) y
/// abre las referencias. `archivos`: nombre de etiqueta → copias.
pub fn resolver_etiquetas(archivos: &BTreeMap<String, Vec<Vec<u8>>>) -> Etiquetas {
    let mut crudas: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (nombre, copias) in archivos {
        let valores = crudas.entry(nombre).or_default();
        for copia in copias {
            let Ok(v) = serde_json::from_slice::<Value>(copia) else { continue };
            if v["replace"].as_bool() == Some(true) {
                valores.clear();
            }
            let texto = |x: &Value| {
                let s = x.as_str().or_else(|| x.get("id").and_then(Value::as_str))?;
                Some(match s.strip_prefix('#') {
                    Some(t) => format!("#{}", completo(t)),
                    None => completo(s),
                })
            };
            valores.extend(v["values"].as_array().into_iter().flatten().filter_map(texto));
            for quitado in v["remove"].as_array().into_iter().flatten().filter_map(texto) {
                valores.remove(&quitado);
            }
        }
    }
    let mut salida = Etiquetas::new();
    for nombre in crudas.keys() {
        let (mut objetos, mut vistas, mut cola) = (BTreeSet::new(), BTreeSet::new(), vec![(*nombre).to_owned()]);
        while let Some(t) = cola.pop() {
            if !vistas.insert(t.clone()) {
                continue;
            }
            for v in crudas.get(t.as_str()).into_iter().flatten() {
                match v.strip_prefix('#') {
                    Some(otra) => cola.push(otra.to_owned()),
                    None => {
                        objetos.insert(v.clone());
                    }
                }
            }
        }
        salida.insert((*nombre).to_owned(), objetos);
    }
    salida
}

/// Las etiquetas que un archivo de etiqueta incluye (`#…`).
pub fn nombradas(copia: &[u8]) -> Vec<String> {
    let v: Value = serde_json::from_slice(copia).unwrap_or_default();
    v["values"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().or_else(|| x.get("id").and_then(Value::as_str))?.strip_prefix('#').map(completo))
        .collect()
}

pub struct Mundo<'a> {
    pub objetos: &'a BTreeSet<String>,
    pub bloques: &'a BTreeSet<String>,
    pub etiquetas: &'a Etiquetas,
    pub recetas: &'a [Receta],
    /// Todas las recetas tal como vienen, de cualquier tipo.
    pub crudas: &'a BTreeMap<String, Value>,
    pub etiquetas_de_bloques: &'a Etiquetas,
    /// Confirmar polvos por «nombre + material conocido».
    pub polvos: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Apagado {
    pub mods: BTreeSet<String>,
    pub etiquetas: BTreeSet<String>,
    pub objetos: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conexion {
    pub objeto: String,
    pub forma: Forma,
    pub material: String,
    pub etiqueta: String,
    pub motivo: String,
    /// También se etiqueta el bloque.
    pub bloque: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resultado {
    pub conexiones: Vec<Conexion>,
    /// Objeto con nombre de algo que no se etiquetó, y por qué.
    pub descartados: BTreeMap<String, String>,
    /// Material → forma → objeto → señal (también lo que ya venía etiquetado).
    pub familias: BTreeMap<String, BTreeMap<Forma, BTreeMap<String, String>>>,
    /// (registro, etiqueta madre, etiqueta hija) que faltaban.
    pub padres: BTreeSet<(&'static str, String, String)>,
}

struct Analisis<'a> {
    m: &'a Mundo<'a>,
    /// Objetos con nombre de forma (cualquier mod, también el juego).
    nombres: BTreeMap<&'a str, (Forma, String)>,
    /// Confirmados: objeto → (forma, material, señal).
    firmes: BTreeMap<&'a str, (Forma, String, String)>,
    /// Mientras se comprueba un objeto: como si ya estuviera en estas etiquetas,
    /// para ver también las recetas que las piden.
    supuesto: Option<(String, [String; 2])>,
    /// Polvos con material conocido que dan de más, y por qué.
    polvos_no: BTreeMap<&'a str, String>,
}

impl<'a> Analisis<'a> {
    fn contiene(&self, i: &Ingrediente, objeto: &str) -> bool {
        i.iter().any(|x| match x.strip_prefix('#') {
            Some(t) => {
                self.m.etiquetas.get(t).is_some_and(|s| s.contains(objeto))
                    || self.supuesto.as_ref().is_some_and(|(o, tags)| o == objeto && tags.iter().any(|x| x == t))
            }
            None => x == objeto,
        })
    }

    /// Los objetos que valen para un ingrediente.
    fn abrir(&self, i: &Ingrediente) -> BTreeSet<String> {
        let mut s = BTreeSet::new();
        for x in i {
            match x.strip_prefix('#') {
                Some(t) => s.extend(self.m.etiquetas.get(t).into_iter().flatten().cloned()),
                None => {
                    s.insert(x.clone());
                }
            }
        }
        s
    }

    /// Recetas de mesa que convierten `n` de `de` (y nada más) en `m` de `a`.
    fn pasos(&self, de: &str, a: &str) -> impl Iterator<Item = (u32, u32)> {
        self.m.recetas.iter().filter_map(move |r| {
            let [(i, n)] = r.entradas.as_slice() else { return None };
            (r.clase == Clase::Mesa && r.salida == a && self.contiene(i, de)).then_some((*n, r.cantidad))
        })
    }

    fn par_de_nueve(&self, chico: &str, grande: &str) -> bool {
        self.pasos(chico, grande).any(|p| p == (9, 1)) && self.pasos(grande, chico).any(|p| p == (1, 9))
    }

    fn firme(&mut self, objeto: &'a str, motivo: String) -> bool {
        if self.firmes.contains_key(objeto) {
            return false;
        }
        let Some((forma, material)) = self.nombres.get(objeto).cloned() else { return false };
        self.firmes.insert(objeto, (forma, material, motivo));
        true
    }

    /// Objetos confirmados de un material en esas formas.
    fn anclas(&self, material: &str, formas: &[Forma]) -> Vec<&'a str> {
        self.firmes.iter().filter(|(_, (f, m, _))| formas.contains(f) && m == material).map(|(o, _)| *o).collect()
    }

    /// Las señales que se ven directamente en recetas y etiquetas.
    fn confirmar(&mut self) {
        use Forma::*;
        let lista: Vec<(&'a str, Forma, String)> = self.nombres.iter().map(|(o, (f, m))| (*o, *f, m.clone())).collect();
        // Etiquetas que ya declaran qué es (comunes o antiguas).
        for (o, f, m) in &lista {
            let etiquetas = self.m.etiquetas;
            let declarada = |ns: &str| {
                let t = format!("{ns}:{}/{}", f.carpeta(), f.material_de(m));
                (!f.carpeta().is_empty() && etiquetas.get(&t).is_some_and(|s| s.contains(*o))).then_some(t)
            };
            if let Some(t) = declarada("c").or_else(|| declarada("forge")) {
                self.firme(o, format!("ya está en {t}"));
            }
        }
        // Pares de 9 a 1 y vuelta.
        let grandes: [(Forma, &[Forma]); 4] = [
            (Lingote, &[Pepita]),
            (Gema, &[Pepita]),
            (Bloque, &[Lingote, Gema]),
            (BloqueBruto, &[Bruto]),
        ];
        for (grande, gm, mat) in &lista {
            let Some((_, chicas)) = grandes.iter().find(|(f, _)| f == gm) else { continue };
            let mut pareja: Vec<&'a str> = lista
                .iter()
                .filter(|(_, f, m)| chicas.contains(f) && m == mat)
                .map(|(o, _, _)| *o)
                .collect();
            // Un bloque puede guardar un objeto que se llama como el material a secas.
            if *gm == Bloque {
                let espacio_g = espacio(grande);
                if let Some(o) = self.m.objetos.get(&format!("{espacio_g}:{mat}")) {
                    pareja.push(o);
                }
            }
            for chico in pareja {
                if self.par_de_nueve(chico, grande) {
                    self.firme(grande, format!("9 {chico} ↔ 1 {grande}"));
                    self.firme(chico, format!("9 {chico} ↔ 1 {grande}"));
                }
            }
        }
        // Horno: de mena, bruto o polvo a lingote o gema del mismo material.
        for r in self.m.recetas.iter().filter(|r| r.clase == Clase::Horno && r.cantidad == 1) {
            let Some((sf, sm)) = self.nombres.get(r.salida.as_str()).cloned() else { continue };
            if !matches!(sf, Lingote | Gema) {
                continue;
            }
            let entradas = self.abrir(&r.entradas[0].0);
            for (o, f, m) in &lista {
                if matches!(f, Mena | Bruto | Polvo) && *m == sm && entradas.contains(*o) {
                    let motivo = format!("horno: {o} → {}", r.salida);
                    self.firme(o, motivo.clone());
                    if let Some(s) = self.m.objetos.get(&r.salida) {
                        self.firme(s, motivo);
                    }
                }
            }
        }
        // Mesa: de un tronco salen de 2 a 4 tablones.
        for (tablon, f, m) in &lista {
            if *f != Tablon {
                continue;
            }
            for (tronco, ft, mt) in &lista {
                if *ft == Tronco && mt == m && self.pasos(tronco, tablon).any(|(n, s)| n == 1 && (2..=4).contains(&s)) {
                    let motivo = format!("receta: 1 {tronco} → {tablon}");
                    self.firme(tronco, motivo.clone());
                    self.firme(tablon, motivo);
                }
            }
        }
        // Familia: lo que una receta saca de un miembro confirmado, hasta que no haya más.
        loop {
            let mut nuevos = Vec::new();
            for (o, f, m) in &lista {
                if self.firmes.contains_key(o) {
                    continue;
                }
                let desde: &[Forma] = match f {
                    Placa | Vara | Pepita | Polvo => &[Lingote, Gema],
                    Tronco => &[Tronco],
                    _ => continue,
                };
                let anclas = self.anclas(m, desde);
                let receta = self.m.recetas.iter().find_map(|r| {
                    if r.clase != Clase::Mesa || r.salida != *o {
                        return None;
                    }
                    anclas.iter().find(|a| r.entradas.iter().any(|(i, _)| self.contiene(i, a)))
                });
                if let Some(a) = receta {
                    nuevos.push((*o, format!("receta: sale de {a}, que ya es de la familia")));
                }
            }
            if nuevos.is_empty() {
                break;
            }
            for (o, motivo) in nuevos {
                self.firme(o, motivo);
            }
        }
    }

    /// Señal más débil: el polvo se llama como un material que ya tiene lingote o gema
    /// del mismo mod o del juego, y ninguna receta lo hace dar de más.
    fn confirmar_polvos(&mut self) {
        use Forma::*;
        let polvos: Vec<(&'a str, String)> =
            self.nombres.iter().filter(|(o, (f, _))| *f == Polvo && !self.firmes.contains_key(**o)).map(|(o, (_, m))| (*o, m.clone())).collect();
        if polvos.is_empty() {
            return;
        }
        // Solo las recetas que nombran alguno: el resto no puede darlos.
        let ids: BTreeSet<&str> = polvos.iter().map(|(o, _)| *o).collect();
        let carpetas: BTreeSet<String> = polvos.iter().map(|(_, m)| format!("c:dusts/{m}")).collect();
        let comunes: Vec<(&str, Value)> = self
            .m
            .crudas
            .iter()
            .filter(|(_, v)| menciona(v, &ids, &carpetas))
            .filter_map(|(id, v)| Some((id.as_str(), normalizar(v)?)))
            .collect();
        for (o, m) in polvos {
            let de = |formas: &[Forma], carpetas: &[String]| -> BTreeSet<String> {
                let mut s: BTreeSet<String> = self.anclas(&m, formas).into_iter().map(str::to_owned).collect();
                carpetas.iter().for_each(|c| s.extend(self.m.etiquetas.get(c).into_iter().flatten().cloned()));
                s
            };
            let metales = de(&[Lingote, Gema], &[format!("c:ingots/{m}"), format!("c:gems/{m}")]);
            let Some(ancla) = metales.iter().find(|a| espacio(a) == espacio(o) || espacio(a) == "minecraft").cloned() else { continue };
            let bloques = de(&[Bloque], &[format!("c:storage_blocks/{m}")]);
            let primas = de(&[Mena, Bruto], &[format!("c:ores/{m}"), format!("c:raw_materials/{m}")]);
            let brutos = de(&[BloqueBruto], &[format!("c:storage_blocks/raw_{m}")]);
            match razon_de_polvo(self.m, &comunes, o, [&metales, &bloques, &primas, &brutos]) {
                Some(razon) => {
                    self.polvos_no.insert(o, razon);
                }
                None => {
                    self.firme(o, format!("nombre + material conocido ({ancla}); señal débil"));
                }
            }
        }
    }

    /// Razón para NO etiquetar algo confirmado: que dé material de más.
    fn veto(&mut self, objeto: &str, forma: Forma, material: &str, etiqueta: &str) -> Option<String> {
        self.supuesto = Some((objeto.to_owned(), [etiqueta.to_owned(), format!("c:{}", forma.carpeta())]));
        let razon = self.razon_de_veto(objeto, forma, material, etiqueta);
        self.supuesto = None;
        razon
    }

    fn razon_de_veto(&self, objeto: &str, forma: Forma, material: &str, etiqueta: &str) -> Option<String> {
        use Forma::*;
        // Lo que ya es de la familia: confirmado o con la etiqueta común.
        let familia = |formas: &[Forma]| -> BTreeSet<String> {
            let mut s: BTreeSet<String> = self.anclas(material, formas).into_iter().map(str::to_owned).collect();
            for f in formas.iter().filter(|f| !f.carpeta().is_empty()) {
                let t = format!("c:{}/{}", f.carpeta(), f.material_de(material));
                s.extend(self.m.etiquetas.get(&t).into_iter().flatten().cloned());
            }
            s
        };
        let mismos = || {
            let mut s = self.m.etiquetas.get(etiqueta).cloned().unwrap_or_default();
            s.insert(objeto.to_owned());
            s
        };
        // Toda conversión de un solo ingrediente entre chico y grande debe ser 9 a 1,
        // con este objeto o con otro de la misma etiqueta (una receta que pida la
        // etiqueta lo aceptaría).
        let proporcion = |chicos: &BTreeSet<String>, grandes: &BTreeSet<String>| -> Option<String> {
            for c in chicos {
                for g in grandes {
                    if c == g {
                        continue;
                    }
                    if let Some((n, s)) = self.pasos(c, g).find(|p| *p != (9, 1)) {
                        return Some(format!("{n} {c} → {s} {g}: no es 9 a 1"));
                    }
                    if let Some((n, s)) = self.pasos(g, c).find(|p| *p != (1, 9)) {
                        return Some(format!("{n} {g} → {s} {c}: no es 1 a 9"));
                    }
                }
            }
            None
        };
        let razon = match forma {
            Bloque => {
                let mut chicos = familia(&[Lingote, Gema]);
                let suelto = format!("{}:{material}", espacio(objeto));
                if self.m.objetos.contains(&suelto) {
                    chicos.insert(suelto);
                }
                proporcion(&chicos, &mismos())
            }
            BloqueBruto => proporcion(&familia(&[Bruto]), &mismos()),
            Pepita => proporcion(&mismos(), &familia(&[Lingote, Gema])),
            // Si las pepitas del mismo mod no van de 9 en 9, su lingote vale otra cosa.
            Lingote | Gema => {
                let propias = familia(&[Pepita]).into_iter().filter(|p| espacio(p) == espacio(objeto)).collect();
                proporcion(&propias, &BTreeSet::from([objeto.to_owned()]))
            }
            _ => None,
        };
        if razon.is_some() {
            return razon;
        }
        // Lo que se fabrica a partir del propio metal no puede valer más al volver.
        // Valores en dieciochavos de lingote.
        let valor = |f: Forma| match f {
            Pepita => 2u64,
            Vara => 9,
            Bloque | BloqueBruto => 162,
            _ => 18,
        };
        if matches!(forma, Tablon | Tronco) {
            return self.veto_de_madera(objeto, forma, &familia(&[if forma == Tablon { Tronco } else { Tablon }]));
        }
        if !matches!(forma, Mena | Bruto | Polvo | Placa | Vara) {
            return None;
        }
        let piezas: Vec<(Forma, BTreeSet<String>)> =
            [Pepita, Lingote, Gema, Bloque, Bruto, BloqueBruto].into_iter().map(|f| (f, familia(&[f]))).collect();
        for r in self.m.recetas.iter().filter(|r| r.clase == Clase::Mesa && r.salida == objeto) {
            // Lo que vale cada hueco que es del mismo metal (el más barato que sirva).
            let gasto: Vec<(Forma, u64)> = r
                .entradas
                .iter()
                .filter_map(|(i, n)| {
                    piezas
                        .iter()
                        .filter(|(_, objetos)| objetos.iter().any(|x| x != objeto && self.contiene(i, x)))
                        .map(|(f, _)| (*f, valor(*f) * u64::from(*n)))
                        .min_by_key(|(_, v)| *v)
                })
                .collect();
            if gasto.is_empty() {
                continue;
            }
            // Deshacer el bloque de bruto no es fabricar de la nada.
            if forma == Bruto && r.entradas.len() == 1 && gasto[0].0 == BloqueBruto {
                continue;
            }
            let total: u64 = gasto.iter().map(|(_, v)| v).sum();
            if matches!(forma, Mena | Bruto) || u64::from(r.cantidad) * valor(forma) > total {
                return Some(format!("se fabrica ({} de una vez) con el mismo material: daría de más", r.cantidad));
            }
        }
        None
    }

    fn veto_de_madera(&self, objeto: &str, forma: Forma, otros: &BTreeSet<String>) -> Option<String> {
        for r in self.m.recetas.iter().filter(|r| r.clase == Clase::Mesa) {
            let [(i, n)] = r.entradas.as_slice() else { continue };
            let gasta_este = self.contiene(i, objeto);
            let gasta_otro = otros.iter().any(|o| self.contiene(i, o));
            let da_este = r.salida == objeto;
            let da_otro = otros.contains(&r.salida);
            // De tronco a tablones, y al revés.
            let a_tablones = if forma == Forma::Tronco { gasta_este && da_otro } else { gasta_otro && da_este };
            let a_tronco = if forma == Forma::Tronco { gasta_otro && da_este } else { gasta_este && da_otro };
            if a_tablones && r.cantidad > 4 * n {
                return Some(format!("salen {} tablones de {n} tronco", r.cantidad));
            }
            if a_tronco && r.cantidad * 4 > *n {
                return Some("los tablones vuelven a ser tronco con ganancia".to_owned());
            }
        }
        None
    }
}

pub fn analizar(m: &Mundo, apagado: &Apagado) -> Resultado {
    let mut r = Resultado::default();
    let mut a = Analisis { m, nombres: BTreeMap::new(), firmes: BTreeMap::new(), supuesto: None, polvos_no: BTreeMap::new() };
    for o in m.objetos {
        match proponer(o) {
            Ok(Some((f, mat))) => {
                if f.necesita_bloque() && !m.bloques.contains(o) {
                    if espacio(o) != "minecraft" {
                        r.descartados.insert(o.clone(), format!("se llama como {} pero no es un bloque", f.nombre()));
                    }
                } else {
                    a.nombres.insert(o, (f, mat));
                }
            }
            Ok(None) => {}
            Err(motivo) if espacio(o) != "minecraft" => {
                r.descartados.insert(o.clone(), motivo.to_owned());
            }
            Err(_) => {}
        }
    }
    a.confirmar();
    if m.polvos {
        a.confirmar_polvos();
    }
    // Primero los vetos, para que las familias solo lleven lo que queda.
    let candidatos: Vec<(&str, (Forma, String))> = a.nombres.iter().map(|(o, v)| (*o, v.clone())).collect();
    for (o, (f, mat)) in &candidatos {
        let objeto = (*o).to_owned();
        let Some((_, _, motivo)) = a.firmes.get(o).cloned() else {
            if espacio(o) != "minecraft" && !ya_etiquetado(m, o, *f, mat) {
                let razon = a.polvos_no.get(o).cloned().unwrap_or_else(|| format!("se llama como {} pero nada más lo confirma", f.nombre()));
                r.descartados.insert(objeto, razon);
            }
            continue;
        };
        let material = f.material_de(mat);
        let etiqueta = match f {
            Forma::Tablon => "minecraft:planks".to_owned(),
            Forma::Tronco => format!("{}:{mat}_logs", espacio(o)),
            _ => format!("c:{}/{material}", f.carpeta()),
        };
        let apuntar = |familias: &mut BTreeMap<String, BTreeMap<Forma, BTreeMap<String, String>>>, motivo: &str| {
            familias.entry(mat.clone()).or_default().entry(*f).or_default().insert(objeto.clone(), motivo.to_owned());
        };
        if ya_etiquetado(m, o, *f, mat) {
            apuntar(&mut r.familias, "ya venía etiquetado");
            continue;
        }
        if espacio(o) == "minecraft" {
            continue;
        }
        let otra = m.etiquetas.iter().find(|(t, s)| {
            !f.carpeta().is_empty()
                && *t != &etiqueta
                && (t.starts_with(&format!("c:{}/", f.carpeta())) || t.starts_with(&format!("forge:{}/", f.carpeta())))
                && !t.ends_with(&format!("/{material}"))
                && s.contains(*o)
        });
        let descarte = if let Some((t, _)) = otra {
            Some(format!("ya está en {t}, que dice otra cosa"))
        } else if apagado.mods.contains(espacio(o)) {
            Some("mod apagado por las excepciones".to_owned())
        } else if apagado.objetos.contains(*o) {
            Some("objeto apagado por las excepciones".to_owned())
        } else if apagado.etiquetas.contains(&etiqueta) {
            Some(format!("etiqueta {etiqueta} apagada por las excepciones"))
        } else {
            a.veto(o, *f, mat, &etiqueta)
        };
        match descarte {
            Some(d) => {
                r.descartados.insert(objeto, d);
            }
            None => {
                apuntar(&mut r.familias, &motivo);
                r.conexiones.push(Conexion {
                    objeto: objeto.clone(),
                    forma: *f,
                    material: mat.clone(),
                    etiqueta,
                    motivo,
                    bloque: f.necesita_bloque(),
                });
            }
        }
    }
    r.padres = padres(m, apagado);
    r
}

/// Carpetas de etiquetas comunes que el puente maneja.
const CARPETAS: [&str; 9] = ["ingots", "nuggets", "gems", "dusts", "plates", "rods", "raw_materials", "storage_blocks", "ores"];

/// Hijas `c:<carpeta>/<x>` que ya existen y cuyos objetos no están en `c:<carpeta>`.
fn padres(m: &Mundo, apagado: &Apagado) -> BTreeSet<(&'static str, String, String)> {
    let mut salida = BTreeSet::new();
    for (registro, etiquetas) in [("item", m.etiquetas), ("block", m.etiquetas_de_bloques)] {
        for (hija, dentro) in etiquetas {
            let Some((carpeta, x)) = hija.strip_prefix("c:").and_then(|t| t.split_once('/')) else { continue };
            if !CARPETAS.contains(&carpeta) || x.contains('/') || dentro.is_empty() {
                continue;
            }
            let madre = format!("c:{carpeta}");
            let falta = !etiquetas.get(&madre).is_some_and(|s| dentro.is_subset(s));
            if falta && !apagado.etiquetas.contains(&madre) && !apagado.etiquetas.contains(hija) {
                salida.insert((registro, madre, hija.clone()));
            }
        }
    }
    salida
}

/// Ya está donde tenía que estar: no hay nada que añadir.
fn ya_etiquetado(m: &Mundo, o: &str, f: Forma, material: &str) -> bool {
    let en = |t: &str| m.etiquetas.get(t).is_some_and(|s| s.contains(o));
    match f {
        Forma::Tablon => en("minecraft:planks"),
        Forma::Tronco => en("minecraft:logs"),
        _ => en(&format!("c:{}/{}", f.carpeta(), f.material_de(material))),
    }
}

fn menciona(v: &Value, ids: &BTreeSet<&str>, etiquetas: &BTreeSet<String>) -> bool {
    match v {
        Value::String(s) => ids.contains(s.as_str()) || etiquetas.contains(s.trim_start_matches('#')),
        Value::Array(a) => a.iter().any(|x| menciona(x, ids, etiquetas)),
        Value::Object(o) => o.values().any(|x| menciona(x, ids, etiquetas)),
        _ => false,
    }
}

/// Cuántos de esos objetos pide o da una lista en forma común.
fn cuantos(m: &Mundo, lista: &Value, objetos: &BTreeSet<String>) -> u64 {
    let vale = |x: &Value| {
        x["item"].as_str().is_some_and(|i| objetos.contains(i))
            || x["etiqueta"].as_str().is_some_and(|t| m.etiquetas.get(t).is_some_and(|s| !s.is_disjoint(objetos)))
    };
    lista.as_array().into_iter().flatten().filter(|x| vale(x)).map(|x| x["cantidad"].as_u64().unwrap_or(1)).sum()
}

/// Mira todas las recetas que dan el polvo: a lo sumo uno por lingote o gema, nueve por
/// bloque, dos por mena o bruto, y alguna fuente tiene que ser del material.
fn razon_de_polvo(m: &Mundo, recetas: &[(&str, Value)], polvo: &str, [metales, bloques, primas, brutos]: [&BTreeSet<String>; 4]) -> Option<String> {
    let este = BTreeSet::from([polvo.to_owned()]);
    let (mut hecho, mut con_fuente) = (false, false);
    for (id, r) in recetas {
        let salen = cuantos(m, &r["salidas"], &este);
        if salen == 0 {
            continue;
        }
        hecho = true;
        for (fuente, tope) in [(metales, 1), (bloques, 9), (primas, 2), (brutos, 18)] {
            let entran = cuantos(m, &r["entradas"], fuente);
            if entran > 0 {
                if salen > tope * entran {
                    return Some(format!("la receta {id} da {salen} polvos de {entran}: daría de más"));
                }
                con_fuente = true;
                break;
            }
        }
    }
    (hecho && !con_fuente).then(|| "solo se hace de otra cosa, que puede valer menos".to_owned())
}

/// Los archivos de etiqueta que hay que sumar: (ruta, JSON). Todo opcional y aditivo.
pub fn archivos(r: &Resultado) -> Vec<(String, String)> {
    let mut tags: BTreeMap<(&str, String), BTreeSet<String>> = BTreeMap::new();
    for c in &r.conexiones {
        let registros: &[&str] = if c.bloque { &["item", "block"] } else { &["item"] };
        for &reg in registros {
            tags.entry((reg, c.etiqueta.clone())).or_default().insert(c.objeto.clone());
            let padre = match c.forma {
                Forma::Tablon => continue,
                Forma::Tronco => "minecraft:logs_that_burn".to_owned(),
                _ => format!("c:{}", c.forma.carpeta()),
            };
            tags.entry((reg, padre)).or_default().insert(format!("#{}", c.etiqueta));
        }
    }
    for (reg, madre, hija) in &r.padres {
        tags.entry((reg, madre.clone())).or_default().insert(format!("#{hija}"));
    }
    tags.into_iter()
        .map(|((reg, tag), valores)| {
            let valores: Vec<Value> = valores.into_iter().map(|v| json!({"id": v, "required": false})).collect();
            (
                format!("tags/{}:{reg}/{}", espacio(&tag), ruta(&tag)),
                json!({"values": valores}).to_string(),
            )
        })
        .collect()
}

// ---- Datos generales ----

fn cosa(v: &Value, salida: &mut Vec<Value>) {
    match v {
        Value::Array(a) => {
            // Varias opciones para un hueco: se dice la primera.
            if let Some(x) = a.first() {
                cosa(x, salida);
            }
        }
        Value::String(s) => salida.push(match s.strip_prefix('#') {
            Some(t) => json!({"etiqueta": completo(t), "cantidad": 1}),
            None => json!({"item": completo(s), "cantidad": 1}),
        }),
        Value::Object(o) => {
            let texto = |k: &str| o.get(k).and_then(Value::as_str);
            let cantidad = o.get("count").or_else(|| o.get("amount")).and_then(Value::as_u64).unwrap_or(1);
            let mut x = if let Some(f) = texto("fluid") {
                json!({"fluido": completo(f), "mb": o.get("amount").and_then(Value::as_u64).unwrap_or(1000)})
            } else if let Some(t) = texto("tag") {
                json!({"etiqueta": completo(t), "cantidad": cantidad})
            } else if let Some(i) = texto("item").or_else(|| texto("id")) {
                match i.strip_prefix('#') {
                    Some(t) => json!({"etiqueta": completo(t), "cantidad": cantidad}),
                    None => json!({"item": completo(i), "cantidad": cantidad}),
                }
            } else if let Some(dentro) = o.get("ingredient").or_else(|| o.get("item")) {
                return cosa(dentro, salida);
            } else {
                return;
            };
            if let Some(p) = o.get("chance").or_else(|| o.get("probability")).and_then(Value::as_f64) {
                x["probabilidad"] = json!(p);
            }
            salida.push(x);
        }
        _ => {}
    }
}

/// Una receta de cualquier tipo en forma común, con los campos que dieron los datos.
pub fn normalizar(v: &Value) -> Option<Value> {
    let tipo = tipo_de(v)?;
    let (mut entradas, mut salidas, mut campos) = (Vec::new(), Vec::new(), Vec::new());
    if let (Some(claves), Some(patron)) = (v.get("key").and_then(Value::as_object), v.get("pattern").and_then(Value::as_array)) {
        campos.push("pattern");
        for (c, i) in claves {
            let n = patron.iter().filter_map(Value::as_str).flat_map(str::chars).filter(|x| c.starts_with(*x)).count();
            let antes = entradas.len();
            cosa(i, &mut entradas);
            if entradas.len() > antes {
                entradas[antes]["cantidad"] = json!(n);
            }
        }
    }
    for (campo, lado) in [
        ("ingredient", false),
        ("ingredients", false),
        ("input", false),
        ("inputs", false),
        ("result", true),
        ("results", true),
        ("output", true),
        ("outputs", true),
    ] {
        let Some(x) = v.get(campo) else { continue };
        let destino = if lado { &mut salidas } else { &mut entradas };
        let antes = destino.len();
        match x {
            Value::Array(a) => a.iter().for_each(|y| cosa(y, destino)),
            uno => cosa(uno, destino),
        }
        if destino.len() > antes {
            campos.push(campo);
        }
    }
    if entradas.is_empty() || salidas.is_empty() {
        return None;
    }
    // Las repetidas de un hueco a otro se juntan.
    let mut juntas: Vec<Value> = Vec::new();
    for e in entradas {
        let igual = juntas.iter_mut().find(|j| j["item"] == e["item"] && j["etiqueta"] == e["etiqueta"] && j["fluido"] == e["fluido"]);
        match (igual, e["cantidad"].as_u64()) {
            (Some(j), Some(n)) => j["cantidad"] = json!(j["cantidad"].as_u64().unwrap_or(0) + n),
            _ => juntas.push(e),
        }
    }
    Some(json!({"tipo": tipo, "entradas": juntas, "salidas": salidas, "senal": format!("campos: {}", campos.join(","))}))
}

/// La estación de un tipo de receta y por qué se sabe.
pub fn estacion(tipo: &str, objetos: &BTreeSet<String>) -> Option<(String, &'static str)> {
    let fija = match tipo {
        "minecraft:crafting_shaped" | "minecraft:crafting_shapeless" | "minecraft:crafting_transmute" => "crafting_table",
        "minecraft:smelting" => "furnace",
        "minecraft:blasting" => "blast_furnace",
        "minecraft:smoking" => "smoker",
        "minecraft:campfire_cooking" => "campfire",
        "minecraft:stonecutting" => "stonecutter",
        "minecraft:smithing_transform" | "minecraft:smithing_trim" => "smithing_table",
        _ => "",
    };
    if !fija.is_empty() {
        return Some((format!("minecraft:{fija}"), "tipo del juego"));
    }
    (espacio(tipo) != "minecraft" && objetos.contains(tipo)).then(|| (tipo.to_owned(), "hay un objeto con el nombre del tipo"))
}

// ---- Recetas calculadas a partir de familias ----

/// Cómo se nombra una cosa de una familia.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Patron {
    /// `c:<carpeta>/<prefijo><material>`
    Comun(&'static str, &'static str),
    /// Un objeto del mod dueño: antes y después del material.
    Propio(String, String),
}

impl Patron {
    fn etiqueta(&self, material: &str) -> Option<String> {
        match self {
            Patron::Comun(c, p) => Some(format!("c:{c}/{p}{material}")),
            Patron::Propio(..) => None,
        }
    }

    fn material<'a>(&self, id: &'a str) -> Option<&'a str> {
        match self {
            Patron::Propio(a, b) => id.strip_prefix(a.as_str())?.strip_suffix(b.as_str()).filter(|m| !m.is_empty()),
            Patron::Comun(..) => None,
        }
    }
}

/// Valor en dieciochavos de lingote.
fn valor(carpeta: &str, prefijo: &str) -> u64 {
    match carpeta {
        "nuggets" => 2,
        "rods" => 9,
        "storage_blocks" => 162,
        "ores" if prefijo.is_empty() => 36,
        _ => 18,
    }
}

/// Una receta de un solo ingrediente, separada en lo que cambia con el material y lo que no.
struct Miembro<'a> {
    id: &'a str,
    cruda: &'a Value,
    material: String,
    /// Por patrón: la salida sin su id (cantidad, azar…).
    salidas: BTreeMap<Patron, Value>,
    fijas: Vec<Value>,
    /// Los demás campos.
    otros: BTreeMap<String, Value>,
}

/// El único ingrediente: id, o etiqueta con `#`.
fn unico(v: &Value) -> Option<String> {
    match v {
        Value::Array(a) if a.len() == 1 => unico(&a[0]),
        Value::String(_) | Value::Object(_) => {
            let i = ingrediente(v)?;
            (i.len() == 1).then(|| i.into_iter().next()).flatten()
        }
        _ => None,
    }
}

fn id_de_salida(v: &Value) -> Option<String> {
    if v.get("fluid").is_some() {
        return None;
    }
    v.as_str().or_else(|| v.get("id").or_else(|| v.get("item"))?.as_str()).map(completo)
}

fn entradas_de(v: &Value) -> Option<(&'static str, &Value)> {
    ["ingredient", "ingredients"].into_iter().find_map(|c| Some((c, v.get(c)?)))
}

fn salidas_de(v: &Value) -> Option<(&'static str, Vec<&Value>)> {
    ["result", "results"].into_iter().find_map(|c| {
        Some((c, match v.get(c)? {
            Value::Array(a) => a.iter().collect(),
            uno => vec![uno],
        }))
    })
}

/// `material` como trozo entero (entre `_`) de la ruta de `id`: (antes, después).
fn partir(id: &str, material: &str) -> Option<(String, String)> {
    let desde = id.find(':')? + 1;
    id[desde..].match_indices(material).find_map(|(i, _)| {
        let (a, b) = (desde + i, desde + i + material.len());
        let borde = |c: Option<char>| c.is_none_or(|c| matches!(c, '_' | ':' | '/'));
        (borde(id[..a].chars().next_back()) && borde(id[b..].chars().next())).then(|| (id[..a].to_owned(), id[b..].to_owned()))
    })
}

/// El material más largo que aparece como trozos enteros de la ruta: (material, antes, después).
fn material_en<'a>(id: &'a str, materiales: &BTreeSet<&str>) -> Option<(&'a str, &'a str, &'a str)> {
    let desde = id.find(':')? + 1;
    let cortes: Vec<usize> = id[desde..].match_indices(['_', '/']).map(|(i, _)| desde + i).collect();
    let inicios = std::iter::once(desde).chain(cortes.iter().map(|c| c + 1));
    let fines: Vec<usize> = cortes.iter().copied().chain([id.len()]).collect();
    inicios
        .flat_map(|a| fines.iter().filter(move |b| **b > a).map(move |b| (a, *b)))
        .filter(|(a, b)| materiales.contains(&id[*a..*b]))
        .max_by_key(|(a, b)| (b - a, usize::MAX - a))
        .map(|(a, b)| (&id[a..b], &id[..a], &id[b..]))
}

/// `c:<carpeta>/<x>` → (carpeta, prefijo, material).
pub fn es_comun(tag: &str) -> bool {
    comun(tag).is_some()
}

fn comun(tag: &str) -> Option<(&'static str, &'static str, &str)> {
    let (carpeta, x) = tag.strip_prefix("c:")?.split_once('/')?;
    let carpeta = *CARPETAS.iter().find(|c| **c == carpeta)?;
    if x.contains('/') {
        return None;
    }
    Some(match x.strip_prefix("raw_").filter(|_| carpeta == "storage_blocks") {
        Some(m) => (carpeta, "raw_", m),
        None => (carpeta, "", x),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Calculada {
    pub id: String,
    pub receta: Value,
    pub motivo: String,
}

pub struct Calculo<'a> {
    pub crudas: &'a BTreeMap<String, Value>,
    pub objetos: &'a BTreeSet<String>,
    /// Con lo que el puente acaba de añadir.
    pub etiquetas: &'a Etiquetas,
    pub preferencia: &'a [String],
    pub apagado: &'a Apagado,
}

type Clave = (String, Patron, Vec<Patron>);

/// Objeto → las etiquetas comunes `c:<carpeta>/<x>` en las que está.
type Formas<'a> = BTreeMap<&'a str, Vec<(&'static str, &'static str, &'a str)>>;

fn formas(etiquetas: &Etiquetas) -> Formas<'_> {
    let mut salida = Formas::new();
    for (tag, dentro) in etiquetas {
        if let Some(forma) = comun(tag) {
            dentro.iter().for_each(|o| salida.entry(o).or_default().push(forma));
        }
    }
    salida
}

/// Valor de un objeto si es alguna forma de ese material.
fn vale(formas: &Formas, objeto: &str, material: &str) -> Option<u64> {
    formas.get(objeto)?.iter().filter(|(_, _, m)| *m == material).map(|(c, p, _)| valor(c, p)).min()
}

/// Las recetas de mesa y horno, a mano por lo que dan.
struct Indice<'a> {
    por_salida: BTreeMap<&'a str, Vec<&'a (&'a str, Receta)>>,
    por_material: BTreeMap<&'a str, Vec<&'a (&'a str, Receta)>>,
}

impl<'a> Indice<'a> {
    fn nuevo(simples: &'a [(&'a str, Receta)], formas: &Formas<'a>) -> Indice<'a> {
        let (mut por_salida, mut por_material) = (BTreeMap::<_, Vec<_>>::new(), BTreeMap::<_, Vec<&(&str, Receta)>>::new());
        for r in simples {
            por_salida.entry(r.1.salida.as_str()).or_default().push(r);
            for (_, _, m) in formas.get(r.1.salida.as_str()).into_iter().flatten() {
                let lista = por_material.entry(*m).or_default();
                if !lista.iter().any(|x| std::ptr::eq(*x, r)) {
                    lista.push(r);
                }
            }
        }
        Indice { por_salida, por_material }
    }

    /// Las que dan algo de este material, y las que dan justo lo que saldría.
    fn para(&self, material: &str, salen: &[(&str, u64)]) -> Vec<&'a (&'a str, Receta)> {
        let mut recetas = self.por_material.get(material).cloned().unwrap_or_default();
        for (s, _) in salen {
            for r in self.por_salida.get(s).into_iter().flatten() {
                if !recetas.iter().any(|x| std::ptr::eq(*x, *r)) {
                    recetas.push(r);
                }
            }
        }
        recetas
    }
}

impl Calculo<'_> {
    fn leer<'b>(&self, id: &'b str, v: &'b Value, materiales: &BTreeSet<&str>, formas: &Formas) -> Option<(Clave, Miembro<'b>)> {
        if condicionada(v) || v.get("key").is_some() {
            return None;
        }
        let tipo = tipo_de(v)?;
        let (campo, cruda) = entradas_de(v)?;
        let entrada = unico(cruda)?;
        let (campo_salida, lista) = salidas_de(v)?;
        // Del juego, solo el horno, y solo para lo que sale de un objeto de un mod.
        let del_juego = espacio(&tipo) == "minecraft";
        if del_juego && !matches!(tipo.as_str(), "minecraft:smelting" | "minecraft:blasting") {
            return None;
        }
        let (patron, material, dueno) = match entrada.strip_prefix('#') {
            Some(t) => {
                let (c, p, m) = comun(t)?;
                if del_juego {
                    return None;
                }
                (Patron::Comun(c, p), m.to_owned(), espacio(&tipo).to_owned())
            }
            None => {
                if espacio(&entrada) == "minecraft" {
                    return None;
                }
                // El material más largo que aparezca.
                let (m, a, b) = material_en(&entrada, materiales)?;
                let dueno = espacio(if del_juego { &entrada } else { &tipo }).to_owned();
                (Patron::Propio(a.to_owned(), b.to_owned()), m.to_owned(), dueno)
            }
        };
        let (mut salidas, mut fijas) = (BTreeMap::new(), Vec::new());
        for x in lista {
            let item = id_de_salida(x)?;
            let en_comun = formas
                .get(item.as_str())
                .and_then(|f| f.iter().find(|(_, _, m)| *m == material))
                .map(|(c, p, _)| Patron::Comun(c, p));
            let propio = (espacio(&item) == dueno).then(|| partir(&item, &material)).flatten().map(|(a, b)| Patron::Propio(a, b));
            match en_comun.or(propio) {
                Some(p) => {
                    let mut resto = x.clone();
                    match resto.as_object_mut() {
                        Some(o) => {
                            o.remove("id");
                            o.remove("item");
                        }
                        None => resto = Value::Null,
                    }
                    if salidas.insert(p, resto).is_some() {
                        return None;
                    }
                }
                None => fijas.push(x.clone()),
            }
        }
        if salidas.is_empty() {
            return None;
        }
        let otros = v
            .as_object()?
            .iter()
            .filter(|(k, _)| ![campo, campo_salida, "type"].contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let clave = (tipo, patron, salidas.keys().cloned().collect());
        Some((clave, Miembro { id, cruda: v, material, salidas, fijas, otros }))
    }

    /// El representante de una etiqueta común: preferidos, luego el juego, luego por id.
    fn representante(&self, tag: &str) -> Option<String> {
        self.etiquetas
            .get(tag)?
            .iter()
            .filter(|o| self.objetos.contains(*o) && !self.apagado.objetos.contains(*o) && !self.apagado.mods.contains(espacio(o)))
            .min_by_key(|o| {
                let pref = self.preferencia.iter().position(|p| p == espacio(o)).unwrap_or(usize::MAX);
                (pref, espacio(o) != "minecraft", (*o).clone())
            })
            .cloned()
    }

    /// Ninguna receta de mesa u horno puede convertir lo que entra o sale en más de lo que
    /// vale, ni hacer lo que entra con menos, ni pedir más material por lo que sale.
    #[allow(clippy::too_many_arguments)]
    fn ganancia(
        &self,
        formas: &Formas,
        recetas: &[&(&str, Receta)],
        material: &str,
        entran: &BTreeSet<String>,
        salen: &[(&str, u64)],
        vale_entrada: u64,
    ) -> Option<String> {
        let abrir = |i: &Ingrediente| -> Vec<String> {
            i.iter()
                .flat_map(|x| match x.strip_prefix('#') {
                    Some(t) => self.etiquetas.get(t).into_iter().flatten().cloned().collect(),
                    None => vec![x.clone()],
                })
                .collect()
        };
        // Por cada salida, lo menos que hoy cuesta: (material, unidades).
        let mut hoy: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
        for (id, r) in recetas {
            let da = vale(formas, &r.salida, material).map(|v| v * u64::from(r.cantidad));
            let pide: Vec<(Vec<String>, u64)> = r.entradas.iter().map(|(i, n)| (abrir(i), u64::from(*n))).collect();
            if let [(cosas, n)] = pide.as_slice() {
                for c in cosas.iter().filter(|c| entran.contains(*c) || salen.iter().any(|(s, _)| s == c)) {
                    if vale(formas, c, material).zip(da).is_some_and(|(v, da)| da > v * n) {
                        return Some(format!("la receta {id} saca de más de {c}"));
                    }
                }
            }
            let gasto: Vec<u64> =
                pide.iter().filter_map(|(cosas, n)| cosas.iter().filter_map(|c| vale(formas, c, material)).min().map(|v| v * n)).collect();
            if gasto.is_empty() {
                continue;
            }
            let gasto: u64 = gasto.iter().sum();
            if entran.contains(&r.salida) && da.is_some_and(|da| gasto < da) {
                return Some(format!("la receta {id} hace {} con menos material", r.salida));
            }
            if salen.iter().any(|(s, _)| *s == r.salida) {
                let unidades = u64::from(r.cantidad);
                let menor = hoy.entry(r.salida.as_str()).or_insert((gasto, unidades));
                if gasto * menor.1 < menor.0 * unidades {
                    *menor = (gasto, unidades);
                }
            }
        }
        salen.iter().find_map(|(s, cuantos)| {
            let (gasto, unidades) = hoy.get(s)?;
            (gasto * cuantos > vale_entrada * unidades).then(|| format!("{s} hoy pide más material: saldría más barato"))
        })
    }

    /// Las recetas que faltan y las notas sobre lo que no se hizo.
    pub fn calcular(&self) -> (Vec<Calculada>, BTreeSet<String>) {
        let materiales: BTreeSet<&str> =
            self.etiquetas.iter().filter(|(_, s)| !s.is_empty()).filter_map(|(t, _)| comun(t).map(|(_, _, m)| m)).collect();
        let formas = formas(self.etiquetas);
        let mut familias: BTreeMap<Clave, Vec<Miembro>> = BTreeMap::new();
        for (id, v) in self.crudas {
            if let Some((clave, m)) = self.leer(id, v, &materiales, &formas) {
                familias.entry(clave).or_default().push(m);
            }
        }
        // Lo que ya está ocupado por tipo (también por recetas con condiciones).
        let ocupado: Vec<(String, String)> = self
            .crudas
            .values()
            .filter_map(|v| {
                let tipo = tipo_de(v)?;
                let cosas: Vec<String> = match entradas_de(v)?.1 {
                    Value::Array(a) => a.iter().filter_map(ingrediente).flatten().collect(),
                    uno => ingrediente(uno)?.into_iter().collect(),
                };
                Some(cosas.into_iter().map(move |c| (tipo.clone(), c)))
            })
            .flatten()
            .collect();
        let simples: Vec<(&str, Receta)> = self.crudas.iter().filter_map(|(id, v)| Some((id.as_str(), leer_receta(v)?))).collect();
        let indice = Indice::nuevo(&simples, &formas);
        let (mut hechas, mut notas) = (BTreeMap::<String, Calculada>::new(), BTreeSet::new());
        let mut obtenidos: BTreeSet<String> = BTreeSet::new();
        // Lo que vale cada unidad de lo calculado, para lo que venga detrás.
        let mut valores: BTreeMap<String, u64> = BTreeMap::new();
        // Primero lo que entra por etiqueta; después, lo que sigue a lo calculado.
        for vuelta in 0..4 {
            let mut nuevos = BTreeSet::new();
            for ((tipo, patron, _), miembros) in &familias {
                if matches!(patron, Patron::Propio(..)) != (vuelta > 0) {
                    continue;
                }
                let conocidos: BTreeSet<&str> = miembros.iter().map(|m| m.material.as_str()).collect();
                if conocidos.len() < 3 {
                    continue;
                }
                let candidatos: BTreeSet<String> = match patron {
                    Patron::Comun(c, p) => self
                        .etiquetas
                        .iter()
                        .filter(|(_, s)| !s.is_empty())
                        .filter_map(|(t, _)| comun(t).filter(|(cc, pp, _)| cc == c && pp == p).map(|(_, _, m)| m.to_owned()))
                        .collect(),
                    Patron::Propio(..) => obtenidos.iter().filter_map(|o| patron.material(o).map(str::to_owned)).collect(),
                };
                let primero = &miembros[0];
                let sin_xp = |o: &BTreeMap<String, Value>| {
                    o.iter().filter(|(k, _)| *k != "experience").map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>()
                };
                let distinto = miembros.iter().any(|m| m.salidas != primero.salidas || sin_xp(&m.otros) != sin_xp(&primero.otros));
                for n in candidatos.iter().filter(|n| !conocidos.contains(n.as_str())) {
                    let (entrada, entran) = match patron {
                        Patron::Comun(..) => {
                            let t = patron.etiqueta(n).unwrap_or_default();
                            let dentro = self.etiquetas.get(&t).cloned().unwrap_or_default();
                            (format!("#{t}"), dentro)
                        }
                        Patron::Propio(a, b) => {
                            let i = format!("{a}{n}{b}");
                            (i.clone(), BTreeSet::from([i]))
                        }
                    };
                    let tomado = ocupado.iter().any(|(t, c)| {
                        t == tipo
                            && (*c == entrada
                                || match c.strip_prefix('#') {
                                    Some(e) => self.etiquetas.get(e).is_some_and(|s| !s.is_disjoint(&entran)),
                                    None => entran.contains(c),
                                })
                    });
                    let apagado = entran.iter().any(|o| self.apagado.objetos.contains(o) || self.apagado.mods.contains(espacio(o)));
                    if tomado || entran.is_empty() || apagado {
                        continue;
                    }
                    if distinto {
                        notas.insert(format!("{tipo} con {entrada}: su familia no está de acuerdo en cantidades o campos"));
                        continue;
                    }
                    let salidas: Option<BTreeMap<&Patron, String>> = primero
                        .salidas
                        .keys()
                        .map(|p| {
                            let o = match p {
                                Patron::Comun(..) => self.representante(&p.etiqueta(n)?)?,
                                Patron::Propio(a, b) => Some(format!("{a}{n}{b}")).filter(|o| self.objetos.contains(o))?,
                            };
                            Some((p, o))
                        })
                        .collect();
                    let Some(salidas) = salidas else {
                        notas.insert(format!("{tipo} con {entrada}: no hay un objeto registrado para lo que saldría"));
                        continue;
                    };
                    let salen: BTreeSet<String> = salidas.values().cloned().collect();
                    let vale_entrada = match patron {
                        Patron::Comun(c, p) => valor(c, p),
                        Patron::Propio(..) => valores.get(&entrada).copied().unwrap_or(18),
                    };
                    let unidades: Vec<(&str, u64)> = primero
                        .salidas
                        .iter()
                        .map(|(p, resto)| (salidas[p].as_str(), resto.get("count").and_then(Value::as_u64).unwrap_or(1)))
                        .collect();
                    let recetas = indice.para(n, &unidades);
                    if let Some(razon) = self.ganancia(&formas, &recetas, n, &entran, &unidades, vale_entrada) {
                        notas.insert(format!("{tipo} con {entrada}: {razon}"));
                        continue;
                    }
                    let limpio = |s: &str| s.trim_start_matches('#').replace([':', '/'], "_");
                    let id = format!("puente:calculada/{}/{}", limpio(tipo), limpio(&entrada));
                    // Dos familias del mismo tipo para la misma entrada: solo la primera.
                    if hechas.contains_key(&id) {
                        continue;
                    }
                    let receta = copiar(primero, miembros, &entrada, &salidas);
                    nuevos.extend(salen.iter().cloned());
                    unidades.iter().for_each(|(s, k)| {
                        valores.insert((*s).to_owned(), vale_entrada / (*k).max(1));
                    });
                    let lista = salen.iter().cloned().collect::<Vec<_>>().join(", ");
                    let motivo = format!("como {} ({} materiales): {entrada} → {lista}", primero.id, conocidos.len());
                    hechas.insert(id.clone(), Calculada { id, receta, motivo });
                }
            }
            if vuelta > 0 && nuevos.is_subset(&obtenidos) {
                break;
            }
            obtenidos.extend(nuevos);
        }
        varias::sumar(self, &formas, &indice, &mut hechas, &mut notas);
        (hechas.into_values().collect(), notas)
    }
}

/// Un extra (experiencia, restos) que dan todos los miembros. Si solo cambia cuánto, el que menos da.
fn extra_comun(extra: &Value, miembros: &[Miembro]) -> Option<Value> {
    if miembros.iter().all(|m| m.fijas.contains(extra)) {
        return Some(extra.clone());
    }
    let sin_cantidad = |v: &Value| {
        let mut o = v.as_object()?.clone();
        let n = o.remove("count").map_or(Some(1), |n| n.as_u64())?;
        Some((o, n))
    };
    let (cual, _) = sin_cantidad(extra)?;
    let suyos = miembros.iter().map(|m| {
        let mut iguales = m.fijas.iter().filter_map(|f| Some((sin_cantidad(f).filter(|(o, _)| *o == cual)?.1, f)));
        // Con dos iguales no se sabe cuál es cuál.
        iguales.next().filter(|_| iguales.next().is_none())
    });
    let suyos: Vec<(u64, &Value)> = suyos.collect::<Option<_>>()?;
    suyos.into_iter().min_by_key(|(n, _)| *n).filter(|(n, _)| *n > 0).map(|(_, f)| f.clone())
}

/// La receta del primer miembro con otra entrada y otras salidas. Las salidas fijas solo
/// se copian si las tienen todos, y nunca más de lo que da el que menos.
fn copiar(primero: &Miembro, miembros: &[Miembro], entrada: &str, salidas: &BTreeMap<&Patron, String>) -> Value {
    fn poner(v: &mut Value, nueva: &str) {
        match v {
            Value::Array(a) => a.iter_mut().for_each(|x| poner(x, nueva)),
            Value::String(s) => *s = nueva.to_owned(),
            Value::Object(o) => {
                let (campo, valor) = match nueva.strip_prefix('#') {
                    Some(t) => ("tag", t),
                    None => (if o.contains_key("id") { "id" } else { "item" }, nueva),
                };
                o.remove("item");
                o.remove("id");
                o.remove("tag");
                o.insert(campo.to_owned(), json!(valor));
            }
            _ => {}
        }
    }
    let mut receta = primero.cruda.clone();
    if let Some((campo, _)) = entradas_de(primero.cruda) {
        poner(&mut receta[campo], entrada);
    }
    let Some((campo, _)) = salidas_de(primero.cruda) else { return receta };
    let mut lista = Vec::new();
    for (patron, resto) in &primero.salidas {
        let item = &salidas[patron];
        lista.push(match resto {
            Value::Object(o) => {
                let mut o = o.clone();
                o.insert("id".to_owned(), json!(item));
                Value::Object(o)
            }
            _ => json!(item),
        });
    }
    lista.extend(primero.fijas.iter().filter_map(|f| extra_comun(f, miembros)));
    receta[campo] = if primero.cruda[campo].is_array() { Value::Array(lista) } else { lista.swap_remove(0) };
    // La experiencia no es material: la menor de la familia.
    if let Some(menor) = miembros.iter().filter_map(|m| m.otros.get("experience")?.as_f64()).min_by(f64::total_cmp) {
        receta["experience"] = json!(menor);
    }
    receta
}

#[path = "varias.rs"]
mod varias;

#[cfg(test)]
#[path = "pruebas.rs"]
mod pruebas;
