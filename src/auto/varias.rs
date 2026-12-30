//! Recetas de máquina con varios ingredientes. Dos casos:
//! - una familia: la misma receta para 3 materiales o más, cambiando solo el material;
//! - aleaciones: dos máquinas que ya coinciden en 3 aleaciones o más se completan entre sí.
use super::*;

const SALIDAS: [&str; 4] = ["result", "results", "output", "outputs"];
const LISTAS: [&str; 2] = ["ingredients", "inputs"];
/// Lo que hacen falta que coincidan para fiarse.
const EJEMPLOS: usize = 3;

/// Un sitio de la receta donde va una cosa.
#[derive(Clone, Debug, PartialEq)]
struct Hueco {
    /// Dónde está el texto, como puntero JSON.
    ruta: String,
    /// Id, o etiqueta con `#`.
    cosa: String,
    cuantos: u64,
    /// Dónde está la cantidad, si se dice.
    ruta_cantidad: Option<String>,
    /// El campo de arriba.
    campo: String,
}

struct Leida<'a> {
    id: &'a str,
    v: &'a Value,
    tipo: String,
    entran: Vec<Hueco>,
    salen: Vec<Hueco>,
    /// Hay algo que no se entiende: un líquido, varias opciones en un hueco…
    dudas: bool,
}

/// Lo que hay en un hueco. `Err` = algo que no se entiende del todo; `None` = no es una cosa.
fn mirar(v: &Value, ruta: &str, fijo: Option<(u64, String)>, campo: &str, objetos: &BTreeSet<String>) -> Result<Option<Hueco>, ()> {
    let hacer = |cosa: String, ruta: String, cantidad: Option<(u64, String)>| Hueco {
        ruta,
        cosa,
        cuantos: cantidad.as_ref().map_or(1, |c| c.0),
        ruta_cantidad: cantidad.map(|c| c.1),
        campo: campo.to_owned(),
    };
    match v {
        Value::String(s) => Ok(match s.strip_prefix('#') {
            Some(t) => Some(hacer(format!("#{}", completo(t)), ruta.to_owned(), fijo)),
            None if objetos.contains(&completo(s)) => Some(hacer(completo(s), ruta.to_owned(), fijo)),
            // Parece el id de algo que no es un objeto.
            None if s.contains(':') => return Err(()),
            None => None,
        }),
        Value::Array(a) if a.len() == 1 => mirar(&a[0], &format!("{ruta}/0"), fijo, campo, objetos),
        Value::Array(a) if a.iter().any(|x| x.is_object() || x.is_string()) => Err(()),
        Value::Object(o) => {
            if ["fluid", "fluid_tag", "chemical", "gas"].iter().any(|k| o.contains_key(*k)) {
                return Err(());
            }
            let cantidad = match ["count", "amount"].into_iter().find_map(|k| Some((k, o.get(k)?))) {
                Some((k, n)) => Some((n.as_u64().filter(|n| *n > 0).ok_or(())?, format!("{ruta}/{k}"))),
                None => fijo,
            };
            if let Some(t) = o.get("tag").and_then(Value::as_str) {
                return Ok(Some(hacer(format!("#{}", completo(t)), format!("{ruta}/tag"), cantidad)));
            }
            for k in ["item", "id", "ingredient"] {
                match o.get(k) {
                    // Un id que no es un objeto registrado puede ser cualquier cosa.
                    Some(x) => return mirar(x, &format!("{ruta}/{k}"), cantidad, campo, objetos)?.map(Some).ok_or(()),
                    None => continue,
                }
            }
            // Un envoltorio que no se conoce: si guarda alguna cosa, no se puede callar.
            if o.values().any(|x| con_textos(x)) { Err(()) } else { Ok(None) }
        }
        _ => Ok(None),
    }
}

fn con_textos(v: &Value) -> bool {
    match v {
        Value::String(_) => true,
        Value::Array(a) => a.iter().any(con_textos),
        Value::Object(o) => o.values().any(con_textos),
        _ => false,
    }
}

/// Un campo que seguro que es algo que se gasta: «secondary», por ejemplo, suele ser algo que sale.
fn es_entrada(campo: &str) -> bool {
    ["ingredient", "input", "base", "addition"].iter().any(|x| campo.contains(x))
}

/// Una «probabilidad» de más de 1 da varias unidades: la cantidad no dice la verdad.
fn da_de_mas(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.iter().any(|(k, x)| match k.as_str() {
            "chance" | "probability" => x.as_f64().is_none_or(|n| n > 1.0),
            _ => da_de_mas(x),
        }),
        Value::Array(a) => a.iter().any(da_de_mas),
        _ => false,
    }
}

fn leer<'a>(id: &'a str, v: &'a Value, objetos: &BTreeSet<String>) -> Option<Leida<'a>> {
    let tipo = tipo_de(v)?;
    if ["key", "pattern", "sequence"].iter().any(|k| v.get(k).is_some()) {
        return None;
    }
    let mut l = Leida { id, v, tipo, entran: Vec::new(), salen: Vec::new(), dudas: false };
    for (campo, x) in v.as_object()? {
        if ["type", "group", "category"].contains(&campo.as_str()) || campo.ends_with("conditions") {
            continue;
        }
        let sale = SALIDAS.contains(&campo.as_str());
        let partes: Vec<(String, &Value)> = match x {
            Value::Array(a) if sale || LISTAS.contains(&campo.as_str()) => {
                a.iter().enumerate().map(|(i, y)| (format!("/{campo}/{i}"), y)).collect()
            }
            uno => vec![(format!("/{campo}"), uno)],
        };
        for (ruta, parte) in partes {
            match mirar(parte, &ruta, None, campo, objetos) {
                Ok(Some(h)) => if sale { &mut l.salen } else { &mut l.entran }.push(h),
                Ok(None) => {}
                Err(()) => l.dudas = true,
            }
        }
    }
    Some(l)
}

/// `material` aparece como trozo entero en algún texto de la receta.
fn nombra(v: &Value, material: &str) -> bool {
    match v {
        Value::String(s) => s.match_indices(material).any(|(i, _)| {
            let borde = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            borde(s[..i].chars().next_back()) && borde(s[i + material.len()..].chars().next())
        }),
        Value::Array(a) => a.iter().any(|x| nombra(x, material)),
        Value::Object(o) => o.iter().any(|(k, x)| k != "type" && nombra(x, material)),
        _ => false,
    }
}

/// La misma receta sin números: para saber si dos hablan de lo mismo.
fn sin_numeros(v: &Value) -> Value {
    match v {
        Value::Number(_) => Value::Null,
        Value::Array(a) => a.iter().map(sin_numeros).collect(),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), sin_numeros(x))).collect()),
        otro => otro.clone(),
    }
}

/// Cambia el texto de un sitio, sin tocar cómo se escribe ahí una etiqueta.
fn poner(v: &mut Value, ruta: &str, cosa: &str) -> Option<()> {
    let sin = cosa.trim_start_matches('#');
    let Some((padre, campo @ ("tag" | "item" | "id"))) = ruta.rsplit_once('/') else {
        *v.pointer_mut(ruta)? = json!(cosa);
        return Some(());
    };
    let o = v.pointer_mut(padre)?.as_object_mut()?;
    let con_marca = o.get(campo)?.as_str()?.starts_with('#');
    match (cosa.starts_with('#'), con_marca, campo) {
        (true, true, _) => o.insert(campo.to_owned(), json!(cosa)),
        (true, false, "tag") | (false, _, "item" | "id") => o.insert(campo.to_owned(), json!(sin)),
        (true, ..) => {
            o.remove(campo);
            o.insert("tag".to_owned(), json!(sin))
        }
        (false, ..) => {
            o.remove(campo);
            o.insert("item".to_owned(), json!(sin))
        }
    };
    Some(())
}

/// Qué acepta cada receta de un tipo, hueco a hueco, para no repetir ninguna.
type Ocupado = BTreeMap<String, Vec<Vec<BTreeSet<String>>>>;

struct Trabajo<'c, 'a> {
    c: &'c Calculo<'a>,
    formas: &'c Formas<'c>,
    indice: &'c Indice<'c>,
    ocupado: Ocupado,
    hechas: &'c mut BTreeMap<String, Calculada>,
    notas: &'c mut BTreeSet<String>,
}

/// Una receta de una familia, vista con uno de sus materiales.
struct Pariente<'a> {
    id: &'a str,
    v: &'a Value,
    material: String,
    plantilla: Value,
    entran: Vec<(Hueco, Patron)>,
    fijas: Vec<String>,
    salen: Vec<(Hueco, Patron)>,
}

pub(super) fn sumar(
    c: &Calculo,
    formas: &Formas,
    indice: &Indice,
    hechas: &mut BTreeMap<String, Calculada>,
    notas: &mut BTreeSet<String>,
) {
    let leidas: Vec<Leida> = c.crudas.iter().filter_map(|(id, v)| leer(id, v, c.objetos)).filter(|l| l.entran.len() > 1).collect();
    let tipos: BTreeSet<&str> = leidas.iter().map(|l| l.tipo.as_str()).filter(|t| espacio(t) != "minecraft").collect();
    let mut t = Trabajo { c, formas, indice, ocupado: Ocupado::new(), hechas, notas };
    let ya: Vec<Value> = t.hechas.values().map(|h| h.receta.clone()).collect();
    for v in c.crudas.values().chain(&ya) {
        let Some(tipo) = tipo_de(v).filter(|x| tipos.contains(x.as_str())) else { continue };
        let cosas = t.lo_que_acepta(v);
        t.ocupado.entry(tipo).or_default().push(cosas);
    }
    t.familias(&leidas);
    t.aleaciones(&leidas);
}

impl Trabajo<'_, '_> {
    fn abrir(&self, cosa: &str) -> BTreeSet<String> {
        match cosa.strip_prefix('#') {
            Some(t) => self.c.etiquetas.get(t).cloned().unwrap_or_default(),
            None => BTreeSet::from([cosa.to_owned()]),
        }
    }

    /// Hueco a hueco, todo lo que vale (también si hay varias opciones).
    fn lo_que_acepta(&self, v: &Value) -> Vec<BTreeSet<String>> {
        fn textos(v: &Value, salida: &mut Vec<String>) {
            match v {
                Value::String(s) => salida.push(match s.strip_prefix('#') {
                    Some(t) => format!("#{}", completo(t)),
                    None => completo(s),
                }),
                Value::Array(a) => a.iter().for_each(|x| textos(x, salida)),
                Value::Object(o) => {
                    if let Some(t) = o.get("tag").and_then(Value::as_str) {
                        salida.push(format!("#{}", completo(t)));
                    }
                    o.iter().filter(|(k, _)| !["tag", "type"].contains(&k.as_str())).for_each(|(_, x)| textos(x, salida));
                }
                _ => {}
            }
        }
        let mut salida = Vec::new();
        for (campo, x) in v.as_object().into_iter().flatten() {
            if campo == "type" || SALIDAS.contains(&campo.as_str()) {
                continue;
            }
            let partes: Vec<&Value> = match x {
                Value::Array(a) if LISTAS.contains(&campo.as_str()) => a.iter().collect(),
                uno => vec![uno],
            };
            for p in partes {
                let mut t = Vec::new();
                textos(p, &mut t);
                salida.push(t.iter().flat_map(|c| self.abrir(c)).collect());
            }
        }
        salida
    }

    /// Alguna receta de ese tipo ya acepta todo esto junto.
    fn tomado(&self, tipo: &str, entran: &[BTreeSet<String>]) -> bool {
        self.ocupado.get(tipo).into_iter().flatten().any(|r| entran.iter().all(|e| r.iter().any(|x| !x.is_disjoint(e))))
    }

    fn apagadas(&self, cosas: &BTreeSet<String>) -> bool {
        cosas.iter().any(|o| self.c.apagado.objetos.contains(o) || self.c.apagado.mods.contains(espacio(o)))
    }

    fn guardar(&mut self, tipo: &str, entradas: &BTreeMap<String, u64>, receta: Value, motivo: String) {
        let limpio = |s: &str| s.trim_start_matches('#').replace([':', '/'], "_");
        let cosas: Vec<String> = entradas.keys().map(|e| limpio(e)).collect();
        let id = format!("puente:calculada/{}/{}", limpio(tipo), cosas.join("__"));
        if self.hechas.contains_key(&id) {
            return;
        }
        let acepta = self.lo_que_acepta(&receta);
        self.ocupado.entry(tipo.to_owned()).or_default().push(acepta);
        self.hechas.insert(id.clone(), Calculada { id, receta, motivo });
    }

    // ---- Familias: cambia un solo material ----

    fn pariente<'b>(&self, l: &Leida<'b>, material: &str) -> Option<Pariente<'b>> {
        let dueno = espacio(&l.tipo);
        let propio = |x: &str| (espacio(x) == dueno).then(|| partir(x, material)).flatten().map(|(a, b)| Patron::Propio(a, b));
        let (mut entran, mut fijas, mut salen) = (Vec::new(), Vec::new(), Vec::new());
        if da_de_mas(l.v) {
            return None;
        }
        for h in &l.entran {
            let patron = match h.cosa.strip_prefix('#') {
                Some(t) => comun(t).filter(|(_, _, m)| *m == material).map(|(c, p, _)| Patron::Comun(c, p)),
                None => propio(&h.cosa),
            };
            match patron {
                Some(_) if !es_entrada(&h.campo) => return None,
                Some(p) => entran.push((h.clone(), p)),
                None => fijas.push(h.cosa.clone()),
            }
        }
        for h in &l.salen {
            let en_comun = self.formas.get(h.cosa.as_str()).and_then(|f| f.iter().find(|(_, _, m)| *m == material));
            if let Some(p) = en_comun.map(|(c, p, _)| Patron::Comun(c, p)).or_else(|| propio(&h.cosa)) {
                salen.push((h.clone(), p));
            }
        }
        // Al menos una entrada común: si no, no se sabría para qué otros materiales vale.
        if salen.is_empty() || !entran.iter().any(|(_, p)| matches!(p, Patron::Comun(..))) {
            return None;
        }
        let mut plantilla = l.v.clone();
        for (h, p) in entran.iter().chain(&salen) {
            *plantilla.pointer_mut(&h.ruta)? = json!(format!("{p:?}"));
        }
        let o = plantilla.as_object_mut()?;
        o.remove("experience");
        o.remove("group");
        // El material sale en un sitio que no se entiende (un líquido, un molde…): mejor no.
        if nombra(&plantilla, material) {
            return None;
        }
        Some(Pariente { id: l.id, v: l.v, material: material.to_owned(), plantilla, entran, fijas, salen })
    }

    fn familias(&mut self, leidas: &[Leida]) {
        let mut familias: BTreeMap<String, Vec<Pariente>> = BTreeMap::new();
        for l in leidas.iter().filter(|l| espacio(&l.tipo) != "minecraft" && !condicionada(l.v)) {
            let materiales: BTreeSet<&str> = l.entran.iter().filter_map(|h| comun(h.cosa.strip_prefix('#')?).map(|(_, _, m)| m)).collect();
            for m in materiales {
                if let Some(p) = self.pariente(l, m) {
                    familias.entry(sin_numeros(&p.plantilla).to_string()).or_default().push(p);
                }
            }
        }
        for parientes in familias.values() {
            let conocidos: BTreeSet<&str> = parientes.iter().map(|p| p.material.as_str()).collect();
            if conocidos.len() >= EJEMPLOS {
                self.familia(parientes, &conocidos);
            }
        }
    }

    fn familia(&mut self, parientes: &[Pariente], conocidos: &BTreeSet<&str>) {
        let primero = &parientes[0];
        let tipo = tipo_de(primero.v).unwrap_or_default();
        let Some(Patron::Comun(carpeta, prefijo)) = primero.entran.iter().map(|(_, p)| p).find(|p| matches!(p, Patron::Comun(..))) else {
            return;
        };
        let candidatos: BTreeSet<&str> = self
            .c
            .etiquetas
            .iter()
            .filter(|(_, s)| !s.is_empty())
            .filter_map(|(t, _)| comun(t).filter(|(c, p, _)| c == carpeta && p == prefijo).map(|(_, _, m)| m))
            .filter(|m| !conocidos.contains(m))
            .collect();
        let distinto = parientes.iter().any(|p| p.plantilla != primero.plantilla);
        for n in candidatos {
            // Las entradas que cambian, ya con este material.
            let cosas: Option<Vec<String>> = primero
                .entran
                .iter()
                .map(|(_, p)| match p {
                    Patron::Comun(..) => p.etiqueta(n).filter(|t| self.c.etiquetas.get(t).is_some_and(|s| !s.is_empty())).map(|t| format!("#{t}")),
                    Patron::Propio(a, b) => Some(format!("{a}{n}{b}")).filter(|o| self.c.objetos.contains(o)),
                })
                .collect();
            let Some(cosas) = cosas else { continue };
            let abiertas: Vec<BTreeSet<String>> = cosas.iter().map(|c| self.abrir(c)).collect();
            let todas: Vec<BTreeSet<String>> = abiertas.iter().cloned().chain(primero.fijas.iter().map(|f| self.abrir(f))).collect();
            let entran: BTreeSet<String> = abiertas.into_iter().flatten().collect();
            let fijas = primero.fijas.iter().filter(|f| !f.starts_with('#')).cloned().collect();
            if self.tomado(&tipo, &todas) || self.apagadas(&entran) || self.apagadas(&fijas) {
                continue;
            }
            let nombre = format!("{tipo} con {}", cosas.iter().chain(&primero.fijas).cloned().collect::<Vec<_>>().join(" + "));
            if distinto {
                self.notas.insert(format!("{nombre}: su familia no está de acuerdo en cantidades o campos"));
                continue;
            }
            let salidas: Option<Vec<String>> = primero
                .salen
                .iter()
                .map(|(_, p)| match p {
                    Patron::Comun(..) => self.c.representante(&p.etiqueta(n)?),
                    Patron::Propio(a, b) => Some(format!("{a}{n}{b}")).filter(|o| self.c.objetos.contains(o)),
                })
                .collect();
            let Some(salidas) = salidas.filter(|s| !self.apagadas(&s.iter().cloned().collect())) else {
                self.notas.insert(format!("{nombre}: no hay un objeto registrado para lo que saldría"));
                continue;
            };
            // Lo propio de la máquina sin valor conocido cuenta como nada: así nunca sale barato.
            let vale_entrada = primero
                .entran
                .iter()
                .zip(&cosas)
                .map(|((h, p), cosa)| {
                    h.cuantos
                        * match p {
                            Patron::Comun(c, p) => valor(c, p),
                            Patron::Propio(..) => vale(self.formas, cosa, n).unwrap_or(0),
                        }
                })
                .sum();
            let mut unidades: BTreeMap<&str, u64> = BTreeMap::new();
            for ((h, _), s) in primero.salen.iter().zip(&salidas) {
                *unidades.entry(s).or_default() += h.cuantos;
            }
            let unidades: Vec<(&str, u64)> = unidades.into_iter().collect();
            if let Some(razon) = self.c.ganancia(self.formas, &self.indice.para(n, &unidades), n, &entran, &unidades, vale_entrada) {
                self.notas.insert(format!("{nombre}: {razon}"));
                continue;
            }
            let mut receta = primero.v.clone();
            let puestas = primero.entran.iter().chain(&primero.salen).zip(cosas.iter().chain(&salidas));
            if puestas.map(|((h, _), cosa)| poner(&mut receta, &h.ruta, cosa)).any(|x| x.is_none()) {
                continue;
            }
            if let Some(o) = receta.as_object_mut() {
                o.remove("group");
            }
            if let Some(menor) = parientes.iter().filter_map(|p| p.v.get("experience")?.as_f64()).min_by(f64::total_cmp) {
                receta["experience"] = json!(menor);
            }
            let mut entradas: BTreeMap<String, u64> = BTreeMap::new();
            cosas.iter().chain(&primero.fijas).for_each(|c| *entradas.entry(c.clone()).or_default() += 1);
            let motivo = format!(
                "como {} ({} materiales): {} → {}",
                primero.id,
                conocidos.len(),
                entradas.keys().cloned().collect::<Vec<_>>().join(" + "),
                salidas.join(", ")
            );
            self.guardar(&tipo, &entradas, receta, motivo);
        }
    }

    // ---- Aleaciones: lo que sabe una máquina, para otra que ya hace las mismas ----

    /// La etiqueta común de una cosa, si está clara.
    fn en_comun(&self, cosa: &str) -> Option<String> {
        if let Some(t) = cosa.strip_prefix('#') {
            return comun(t).map(|_| t.to_owned());
        }
        match self.formas.get(cosa)?.as_slice() {
            [(c, p, m)] => Some(format!("c:{c}/{p}{m}")),
            _ => None,
        }
    }

    fn aleacion<'l, 'b>(&self, l: &'l Leida<'b>) -> Option<Aleacion<'l, 'b>> {
        let mia = espacio(&l.tipo) != "minecraft" || l.tipo == "minecraft:crafting_shapeless";
        let [sale] = l.salen.as_slice() else { return None };
        if sale.cosa.starts_with('#') || l.entran.iter().any(|h| !es_entrada(&h.campo)) {
            return None;
        }
        if !mia || l.dudas || con_azar(l.v) || condicionada(l.v) {
            return None;
        }
        let mut entran: BTreeMap<String, u64> = BTreeMap::new();
        for h in &l.entran {
            *entran.entry(self.en_comun(&h.cosa)?).or_default() += h.cuantos;
        }
        let materiales: BTreeSet<&str> = entran.keys().filter_map(|t| comun(t).map(|(_, _, m)| m)).collect();
        (materiales.len() > 1).then_some(())?;
        Some(Aleacion { l, entran, sale: (self.en_comun(&sale.cosa)?, sale.cuantos) })
    }

    fn aleaciones(&mut self, leidas: &[Leida]) {
        let mut por_tipo: BTreeMap<&str, Vec<Aleacion>> = BTreeMap::new();
        for l in leidas {
            if let Some(a) = self.aleacion(l) {
                por_tipo.entry(&l.tipo).or_default().push(a);
            }
        }
        for (tipo, suyas) in por_tipo.iter().filter(|(t, _)| espacio(t) != "minecraft") {
            for (otro, ajenas) in por_tipo.iter().filter(|(t, _)| *t != tipo) {
                let iguales: BTreeSet<_> =
                    suyas.iter().filter(|a| ajenas.iter().any(|b| a.entran == b.entran && a.sale == b.sale)).map(|a| &a.entran).collect();
                // Con lo mismo sacan cosas distintas: no son la misma clase de máquina.
                let chocan = suyas.iter().any(|a| ajenas.iter().any(|b| a.entran == b.entran && a.sale != b.sale));
                if iguales.len() < EJEMPLOS || chocan {
                    continue;
                }
                for a in ajenas.iter().filter(|a| !suyas.iter().any(|b| b.entran == a.entran)) {
                    self.pasar(tipo, suyas, a, &format!("{otro} y {tipo} comparten {} aleaciones", iguales.len()));
                }
            }
        }
    }

    fn pasar(&mut self, tipo: &str, suyas: &[Aleacion], a: &Aleacion, porque: &str) {
        let abiertas: Vec<BTreeSet<String>> = a.entran.keys().map(|t| self.abrir(&format!("#{t}"))).collect();
        if abiertas.iter().any(|s| s.is_empty() || self.apagadas(s)) || self.tomado(tipo, &abiertas) {
            return;
        }
        let lista = a.entran.iter().map(|(t, n)| format!("{n} #{t}")).collect::<Vec<_>>().join(" + ");
        let nombre = format!("{tipo} con {lista}");
        let resto = |x: &Aleacion| {
            let mut v = x.l.v.clone();
            if let Some(o) = v.as_object_mut() {
                let campos = x.l.entran.iter().chain(&x.l.salen).map(|h| h.campo.as_str());
                campos.chain(["experience", "group"]).for_each(|c| {
                    o.remove(c);
                });
            }
            v
        };
        let comun_a_todas = resto(&suyas[0]);
        if suyas.iter().any(|x| resto(x) != comun_a_todas) {
            self.notas.insert(format!("{nombre}: las aleaciones de esa máquina no están de acuerdo en los demás campos"));
            return;
        }
        let Some(sale) = self.c.representante(&a.sale.0) else {
            self.notas.insert(format!("{nombre}: no hay un objeto registrado para lo que saldría"));
            return;
        };
        // Si lo que sale ya se puede multiplicar en la mesa o el horno, no se le da otra puerta.
        let material = comun(&a.sale.0).map_or("", |(_, _, m)| m);
        let salen = [(sale.as_str(), a.sale.1)];
        let recetas = self.indice.para(material, &salen);
        if let Some(razon) = self.c.ganancia(self.formas, &recetas, material, &BTreeSet::new(), &salen, u64::from(u32::MAX)) {
            self.notas.insert(format!("{nombre}: {razon}"));
            return;
        }
        let Some(mut receta) = suyas.iter().find_map(|x| x.con(suyas, &a.entran, &sale, a.sale.1)) else {
            self.notas.insert(format!("{nombre}: no se sabe cómo escribe esa máquina las cantidades"));
            return;
        };
        if let Some(o) = receta.as_object_mut() {
            o.remove("group");
        }
        if let Some(menor) = suyas.iter().filter_map(|x| x.l.v.get("experience")?.as_f64()).min_by(f64::total_cmp) {
            receta["experience"] = json!(menor);
        }
        let entradas = a.entran.iter().map(|(t, n)| (format!("#{t}"), *n)).collect();
        self.guardar(tipo, &entradas, receta, format!("como {} ({porque}): {lista} → {} {sale}", a.l.id, a.sale.1));
    }
}

struct Aleacion<'l, 'b> {
    l: &'l Leida<'b>,
    /// Etiqueta común → cuántos.
    entran: BTreeMap<String, u64>,
    sale: (String, u64),
}

impl Aleacion<'_, '_> {
    /// Esta receta con otras entradas y otra salida, escritas como lo hace su máquina.
    fn con(&self, suyas: &[Aleacion], entran: &BTreeMap<String, u64>, sale: &str, cuantos: u64) -> Option<Value> {
        let mut receta = self.l.v.clone();
        let fija = |receta: &mut Value, h: &Hueco, n: u64| -> Option<()> {
            match &h.ruta_cantidad {
                Some(r) => *receta.pointer_mut(r)? = json!(n),
                None if n != 1 => return None,
                None => {}
            }
            Some(())
        };
        let hueco = self.l.salen.first()?;
        poner(&mut receta, &hueco.ruta, sale)?;
        fija(&mut receta, hueco, cuantos)?;
        let campo = &self.l.entran.first()?.campo;
        if LISTAS.contains(&campo.as_str()) && self.l.entran.iter().all(|h| h.campo == *campo) {
            // Una lista: se rehace con un hueco suyo de molde.
            let molde = self.l.entran.iter().find(|h| h.ruta_cantidad.is_some()).or(self.l.entran.first())?;
            let sitio: String = molde.ruta.split('/').take(3).collect::<Vec<_>>().join("/");
            let repite = suyas.iter().any(|x| x.l.entran.iter().enumerate().any(|(i, h)| x.l.entran[..i].iter().any(|o| o.cosa == h.cosa)));
            let tope = suyas.iter().map(|x| x.l.entran.len()).max()?;
            let mut lista = Vec::new();
            for (t, n) in entran {
                let mut copia = receta.clone();
                poner(&mut copia, &molde.ruta, &format!("#{t}"))?;
                let veces = if molde.ruta_cantidad.is_some() {
                    fija(&mut copia, molde, *n)?;
                    1
                } else {
                    (*n == 1 || repite).then_some(*n)?
                };
                let hecho = copia.pointer(&sitio)?.clone();
                if lista.len() as u64 + veces > tope as u64 {
                    return None;
                }
                lista.extend((0..veces).map(|_| hecho.clone()));
            }
            receta[campo.as_str()] = Value::Array(lista);
            return Some(receta);
        }
        // Un campo por entrada: las cantidades se emparejan de mayor a menor.
        if self.l.entran.len() != entran.len() {
            return None;
        }
        let mut huecos: Vec<&Hueco> = self.l.entran.iter().collect();
        huecos.sort_by_key(|h| std::cmp::Reverse(h.cuantos));
        let mut cosas: Vec<(&String, &u64)> = entran.iter().collect();
        cosas.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
        for (h, (t, n)) in huecos.into_iter().zip(cosas) {
            // Primero la cantidad: `poner` puede cambiar el nombre del campo, no su sitio.
            fija(&mut receta, h, *n)?;
            poner(&mut receta, &h.ruta, &format!("#{t}"))?;
        }
        Some(receta)
    }
}

#[cfg(test)]
#[path = "pruebas_varias.rs"]
mod pruebas;
