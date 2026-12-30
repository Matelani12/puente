//! `puente:propiedades`: cómo es cada material (color y fuerza), para que un mod pueda hacer cosas
//! con uno que no conoce. Se mira lo que ya trae el juego cargado; lo que no se sabe, no se dice.
mod color;
mod puro;

use mod_api::{Host, Identifier, ItemKey, PackType, Registrar, RegistryKey, RegistryOptions, ServerHost, Tag, TagMembers};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::sync::Arc;

pub const TIPO: &str = "puente:propiedades";
/// El color de un objeto según sus dibujos, para el juego del jugador: un servidor sin pantalla no los tiene.
type Color = Arc<dyn Fn(&dyn Host, &str) -> Option<String> + Send + Sync>;
const COLOR: RegistryKey<Color> = RegistryKey::new("puente:color_v1");
/// Nadie dibuja un objeto con más.
const PNG: u64 = 1 << 20;

pub fn publicar(r: &mut dyn Registrar) {
    r.declare_registry(COLOR, RegistryOptions::new());
    r.register_entry(COLOR, "puente:color", Arc::new(|host: &dyn Host, item: &str| color_de(host, item)));
}

fn a_json(t: &Tag) -> Value {
    match t {
        Tag::Byte(n) => json!(n),
        Tag::Short(n) => json!(n),
        Tag::Int(n) => json!(n),
        Tag::Long(n) => json!(n),
        Tag::Float(n) => json!(f64::from(f32::from_bits(*n))),
        Tag::Double(n) => json!(f64::from_bits(*n)),
        Tag::String(s) => json!(s.to_string_lossy()),
        Tag::List(l) => l.iter().map(a_json).collect(),
        Tag::Compound(c) => Value::Object(c.iter().map(|(k, v)| (k.to_string_lossy().to_string(), a_json(v))).collect()),
        _ => Value::Null,
    }
}

fn miembros(host: &dyn Host, registro: &str, etiqueta: &str) -> Vec<String> {
    let (Ok(r), Ok(e)) = (Identifier::parse(registro), Identifier::parse(etiqueta)) else { return Vec::new() };
    match host.tags().registry_tag(&r, &e) {
        TagMembers::Members(m) => m.iter().map(ToString::to_string).collect(),
        _ => Vec::new(),
    }
}

fn archivo(host: &dyn Host, id: &str) -> Option<Vec<u8>> {
    let mut todo = Vec::new();
    host.open_resource(PackType::ClientResources, &Identifier::parse(id).ok()?).ok()??.take(PNG).read_to_end(&mut todo).ok()?;
    Some(todo)
}

/// El color del dibujo del objeto. Un servidor sin pantalla no tiene dibujos: ahí no se dice, y el
/// mod que lo quiera lo pide en el juego del jugador ([`COLOR`]).
fn color_de(host: &dyn Host, item: &str) -> Option<String> {
    let (ns, ruta) = item.split_once(':')?;
    let modelo = archivo(host, &format!("{ns}:models/item/{ruta}.json")).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let capa = modelo.as_ref().and_then(|m| m["textures"]["layer0"].as_str());
    let dibujo = capa.map_or_else(|| (ns, format!("item/{ruta}")), |t| t.split_once(':').map_or(("minecraft", t.to_owned()), |(n, r)| (n, r.to_owned())));
    archivo(host, &format!("{}:textures/{}.png", dibujo.0, dibujo.1)).and_then(|p| color::de_png(&p))
}

/// Lo que se repite para todas las herramientas.
struct Mirar<'a> {
    host: &'a dyn Host,
    /// Lo que no pica cada nivel del juego.
    niveles: Vec<HashSet<String>>,
    vistos: HashMap<String, Option<usize>>,
}

impl Mirar<'_> {
    /// El mejor nivel del juego que no pica menos que esa etiqueta; si varios son iguales, el más bajo.
    fn nivel(&mut self, etiqueta: &str) -> Option<usize> {
        if let Some(n) = self.vistos.get(etiqueta) {
            return *n;
        }
        let no: HashSet<String> = miembros(self.host, "minecraft:block", etiqueta).into_iter().collect();
        let mejor = (0..self.niveles.len()).rev().find(|n| no.is_subset(&self.niveles[*n]));
        let n = mejor.and_then(|m| (0..=m).find(|n| self.niveles[*n] == self.niveles[m]));
        self.vistos.insert(etiqueta.to_owned(), n);
        n
    }

    fn herramienta(&mut self, clase: usize, id: &str, key: ItemKey) -> Option<puro::Herramienta> {
        let lee = |c: &str| self.host.item_default_component(key, c).as_ref().map(a_json);
        let (tool, atributos) = (lee("minecraft:tool")?, lee("minecraft:attribute_modifiers").unwrap_or_default());
        Some(puro::Herramienta {
            id: id.to_owned(),
            clase,
            durabilidad: i64::from(self.host.max_damage(key)?),
            velocidad: puro::velocidad(clase, &tool),
            dano: puro::dano(clase, &atributos),
            nivel: puro::lo_que_no_pica(&tool).and_then(|e| self.nivel(e)),
        })
    }
}

/// Una entrada por cada metal con etiqueta (`c:ingots/<metal>`) del que se sepa algo.
pub fn datos(host: &dyn ServerHost, metales: &[Value]) -> Vec<Value> {
    let host: &dyn Host = host;
    let mut de_quien: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let lingotes = |m: &Value| -> Vec<String> { m["valor"]["items"].as_array().into_iter().flatten().filter_map(|i| Some(i.as_str()?.to_owned())).collect() };
    for (n, m) in metales.iter().enumerate() {
        lingotes(m).into_iter().for_each(|i| de_quien.entry(i).or_default().push(n));
    }
    let niveles = puro::NIVELES.map(|n| miembros(host, "minecraft:block", &format!("minecraft:incorrect_for_{n}_tool")).into_iter().collect()).into();
    let mut mirar = Mirar { host, niveles, vistos: HashMap::new() };
    let mut hechas: Vec<Vec<puro::Herramienta>> = vec![Vec::new(); metales.len()];
    let mut vistas = BTreeSet::new();
    for (clase, (etiqueta, _)) in puro::CLASES.iter().enumerate() {
        for id in miembros(host, "minecraft:item", etiqueta) {
            if !vistas.insert(id.clone()) {
                continue;
            }
            let Some(key) = Identifier::parse(&id).ok().and_then(|i| host.item_key(&i)) else { continue };
            let Some(repara) = host.item_default_component(key, "minecraft:repairable").as_ref().map(a_json) else { continue };
            let con: Vec<String> = match &repara["items"] {
                Value::String(s) => s.strip_prefix('#').map_or_else(|| vec![s.clone()], |t| miembros(host, "minecraft:item", t)),
                Value::Array(a) => a.iter().filter_map(|v| Some(v.as_str()?.to_owned())).collect(),
                _ => continue,
            };
            let quienes: BTreeSet<usize> = con.iter().filter_map(|i| de_quien.get(i)).flatten().copied().collect();
            // La que se repara con varios metales no dice cómo es ninguno.
            if let ([n], Some(h)) = (&quienes.into_iter().collect::<Vec<_>>()[..], mirar.herramienta(clase, &id, key)) {
                hechas[*n].push(h);
            }
        }
    }
    metales
        .iter()
        .zip(hechas)
        .filter_map(|(m, hechas)| {
            let id = m["id"].as_str()?;
            let items = lingotes(m);
            let mut valor = json!({"nombre": puro::nombre(id), "items": items});
            let color = items.iter().find_map(|i| color_de(host, i));
            let herramienta = puro::juntar(hechas);
            if let Some(c) = color {
                valor["color"] = json!(c);
            }
            if let Some(h) = herramienta {
                valor["herramienta"] = h;
            }
            Some(json!({"id": id, "valor": valor}))
        })
        .collect()
}

pub fn informe(entradas: &[Value]) -> Vec<String> {
    if entradas.is_empty() {
        return vec!["Ningún mod trae metales con etiqueta c:ingots".to_owned()];
    }
    let linea = |e: &Value| {
        let (v, h) = (&e["valor"], &e["valor"]["herramienta"]);
        let nombre = v["nombre"].as_str().unwrap_or("");
        match h.is_null() {
            true => format!("- {nombre}: sin herramientas propias"),
            false => format!("- {nombre}: dura {}, pica a {}, daño {}, nivel {}", h["durabilidad"], h["velocidad"], h["dano"], h["nivel"].as_str().unwrap_or("")),
        }
    };
    std::iter::once("Materiales que otros mods pueden usar:".to_owned()).chain(entradas.iter().map(linea)).collect()
}
