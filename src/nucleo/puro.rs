//! Lógica pura del núcleo: versiones, anuncios, excepciones, orden y límites de
//! llamadas (anidadas y por petición). No usa la API del juego, para poder probarla aparte.
use serde_json::Value;
use std::cell::Cell;
use std::collections::BTreeSet;

pub const CONTRATO: Version = Version(1, 0);
/// Llamadas a otros mods que pueden estar abiertas a la vez en un hilo.
pub const PROFUNDIDAD: u32 = 8;
/// Llamadas a otros mods que caben en una petición inicial, anidadas o no.
pub const LLAMADAS: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32);

impl Version {
    pub fn leer(v: Option<&Value>) -> Option<Version> {
        let [mayor, menor] = v?.as_array()?.as_slice() else { return None };
        Some(Version(u32::try_from(mayor.as_u64()?).ok()?, u32::try_from(menor.as_u64()?).ok()?))
    }

    /// Lo ofrecido (`self`) sirve a quien pide `pedida`.
    pub fn sirve(self, pedida: Version) -> bool {
        self.0 == pedida.0 && self.1 >= pedida.1
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.0, self.1)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Servicio {
    pub nombre: String,
    pub firma: String,
    pub version: Version,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Anuncio {
    pub version: String,
    pub datos: Vec<(String, Version)>,
    pub servicios: Vec<Servicio>,
    pub escucha: Vec<String>,
}

/// `id:nombre`, sin partes vacías.
pub fn nombre_valido(nombre: &str) -> bool {
    nombre.split_once(':').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
}

fn lista<'a>(v: &'a Value, campo: &str) -> Result<&'a [Value], String> {
    match v.get(campo) {
        None => Ok(&[]),
        Some(Value::Array(a)) => Ok(a),
        Some(_) => Err(format!("«{campo}» no es una lista")),
    }
}

fn nombre(v: Option<&Value>) -> Result<String, String> {
    v.and_then(Value::as_str)
        .filter(|n| nombre_valido(n))
        .map(str::to_owned)
        .ok_or_else(|| "hay un nombre sin la forma id:nombre".to_owned())
}

pub fn leer_anuncio(id: &str, texto: &str) -> Result<Anuncio, String> {
    let v: Value = serde_json::from_str(texto).map_err(|_| "el anuncio no es JSON".to_owned())?;
    let contrato = Version::leer(v.get("contrato")).ok_or("el anuncio no dice el contrato")?;
    if contrato.0 != CONTRATO.0 {
        return Err(format!("contrato {contrato}; este puente habla {CONTRATO}"));
    }
    if v.get("mod").and_then(Value::as_str) != Some(id) {
        return Err(format!("el anuncio no lleva su id «{id}»"));
    }
    let mut anuncio = Anuncio {
        version: v.get("version").and_then(Value::as_str).unwrap_or("?").to_owned(),
        ..Anuncio::default()
    };
    for d in lista(&v, "datos")? {
        let version = Version::leer(d.get("version")).ok_or("un dato no dice su versión")?;
        anuncio.datos.push((nombre(d.get("tipo"))?, version));
    }
    for s in lista(&v, "servicios")? {
        anuncio.servicios.push(Servicio {
            nombre: nombre(s.get("nombre"))?,
            firma: s.get("firma").and_then(Value::as_str).ok_or("un servicio no dice su firma")?.to_owned(),
            version: Version::leer(s.get("version")).ok_or("un servicio no dice su versión")?,
        });
    }
    for e in lista(&v, "escucha")? {
        anuncio.escucha.push(nombre(Some(e))?);
    }
    Ok(anuncio)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entrada {
    pub origen: String,
    pub id: String,
    pub valor: Value,
}

/// La respuesta de `datos` de un mod: `[{id, valor}]`.
pub fn leer_entradas(origen: &str, v: &Value) -> Result<Vec<Entrada>, String> {
    let lista = v.as_array().ok_or("«datos» no devolvió una lista")?;
    let mut vistas = BTreeSet::new();
    let mut salida = Vec::new();
    for e in lista {
        let id = e.get("id").and_then(Value::as_str).ok_or("hay una entrada sin id")?;
        if !vistas.insert(id) {
            return Err(format!("id repetido: {id}"));
        }
        salida.push(Entrada {
            origen: origen.to_owned(),
            id: id.to_owned(),
            valor: e.get("valor").cloned().unwrap_or(Value::Null),
        });
    }
    Ok(salida)
}

/// Lo que el usuario apaga, y a quién prefiere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Excepciones {
    mods: BTreeSet<String>,
    tipos: BTreeSet<String>,
    /// (tipo, origen o cualquiera, id)
    entradas: Vec<(String, Option<String>, String)>,
    preferencia: Vec<String>,
    etiquetas: BTreeSet<String>,
    objetos: BTreeSet<String>,
}

impl Excepciones {
    pub const VACIAS: Excepciones = Excepciones {
        mods: BTreeSet::new(),
        tipos: BTreeSet::new(),
        entradas: Vec::new(),
        preferencia: Vec::new(),
        etiquetas: BTreeSet::new(),
        objetos: BTreeSet::new(),
    };

    /// Suma las de un archivo. Si el archivo está mal, no cambia nada.
    pub fn sumar(&mut self, texto: &str) -> Result<(), String> {
        let v: Value = serde_json::from_str(texto).map_err(|_| "no es JSON".to_owned())?;
        let v_obj = v.as_object().ok_or("no es un objeto JSON")?;
        if let Some(clave) = v_obj.keys().find(|k| !["mods", "tipos", "entradas", "preferencia", "etiquetas", "objetos"].contains(&k.as_str())) {
            return Err(format!("clave desconocida: {clave}"));
        }
        let textos = |campo: &str| -> Result<Vec<String>, String> {
            lista(&v, campo)?
                .iter()
                .map(|x| x.as_str().map(str::to_owned).ok_or_else(|| format!("«{campo}» solo admite textos")))
                .collect()
        };
        let (mods, tipos, preferencia) = (textos("mods")?, textos("tipos")?, textos("preferencia")?);
        let (etiquetas, objetos) = (textos("etiquetas")?, textos("objetos")?);
        let mut entradas = Vec::new();
        for e in lista(&v, "entradas")? {
            let campo = |c: &str| e.get(c).and_then(Value::as_str).map(str::to_owned);
            let (Some(tipo), Some(id)) = (campo("tipo"), campo("id")) else {
                return Err("cada entrada necesita «tipo» e «id»".to_owned());
            };
            entradas.push((tipo, campo("origen"), id));
        }
        self.mods.extend(mods);
        self.tipos.extend(tipos);
        self.entradas.extend(entradas);
        self.preferencia.extend(preferencia);
        self.etiquetas.extend(etiquetas);
        self.objetos.extend(objetos);
        Ok(())
    }

    /// (mods, etiquetas, objetos) apagados.
    pub fn apagados(&self) -> (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>) {
        (self.mods.clone(), self.etiquetas.clone(), self.objetos.clone())
    }

    /// Los mods que el usuario prefiere, en orden.
    pub fn preferencia(&self) -> &[String] {
        &self.preferencia
    }

    pub fn apaga_mod(&self, id: &str) -> bool {
        self.mods.contains(id)
    }

    pub fn apaga_tipo(&self, tipo: &str) -> bool {
        self.tipos.contains(tipo)
    }

    pub fn apaga_entrada(&self, tipo: &str, e: &Entrada) -> bool {
        self.entradas
            .iter()
            .any(|(t, o, id)| t == tipo && *id == e.id && o.as_deref().is_none_or(|o| o == e.origen))
    }

    /// Menor es más preferido; a igual puesto decide el nombre.
    pub fn puesto<'a>(&self, origen: &'a str) -> (usize, &'a str) {
        (self.preferencia.iter().position(|p| p == origen).unwrap_or(usize::MAX), origen)
    }
}

/// Orden fijo, sin depender del orden de carga: por id y, dentro de cada id,
/// primero el preferido.
pub fn ordenar(entradas: &mut [Entrada], exc: &Excepciones) {
    entradas.sort_by(|a, b| a.id.cmp(&b.id).then_with(|| exc.puesto(&a.origen).cmp(&exc.puesto(&b.origen))));
}

thread_local! {
    /// Peticiones y llamadas abiertas en este hilo.
    static MARCOS: Cell<u32> = const { Cell::new(0) };
    static ABIERTAS: Cell<u32> = const { Cell::new(0) };
    /// Llamadas hechas desde que empezó la petición inicial.
    static HECHAS: Cell<u32> = const { Cell::new(0) };
}

/// Algo que se está atendiendo. Al soltar la más exterior (también con panic), la
/// cuenta de llamadas vuelve a cero.
pub struct Peticion(());

impl Peticion {
    pub fn abrir() -> Peticion {
        MARCOS.with(|n| n.set(n.get() + 1));
        Peticion(())
    }
}

impl Drop for Peticion {
    fn drop(&mut self) {
        MARCOS.with(|n| {
            n.set(n.get().saturating_sub(1));
            if n.get() == 0 {
                HECHAS.with(|h| h.set(0));
            }
        });
    }
}

/// Una llamada abierta a otro mod; al soltarse deja de contar (también con panic).
pub struct Nivel {
    _peticion: Peticion,
}

impl Nivel {
    pub fn abrir() -> Result<Nivel, String> {
        if ABIERTAS.with(Cell::get) >= PROFUNDIDAD {
            return Err(format!("cortado: más de {PROFUNDIDAD} llamadas anidadas"));
        }
        if HECHAS.with(Cell::get) >= LLAMADAS {
            return Err(format!("cortado: más de {LLAMADAS} llamadas en una petición"));
        }
        ABIERTAS.with(|n| n.set(n.get() + 1));
        HECHAS.with(|n| n.set(n.get() + 1));
        Ok(Nivel { _peticion: Peticion::abrir() })
    }
}

/// Deshacer algo a medias cabe siempre, aunque la petición ya no admita más llamadas:
/// si no, lo que se quitó se perdería. Solo una llamada, sin nada anidado.
pub fn con_una_llamada_mas<T>(hacer: impl FnOnce() -> T) -> T {
    let antes = HECHAS.with(Cell::get);
    HECHAS.with(|h| h.set(antes.min(LLAMADAS - 1)));
    let salida = hacer();
    HECHAS.with(|h| h.set(h.get().max(antes)));
    salida
}

impl Drop for Nivel {
    fn drop(&mut self) {
        ABIERTAS.with(|n| n.set(n.get().saturating_sub(1)));
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    fn anuncio(v: Value) -> Result<Anuncio, String> {
        leer_anuncio("a", &v.to_string())
    }

    #[test]
    fn versiones() {
        assert!(Version(1, 2).sirve(Version(1, 0)));
        assert!(Version(1, 0).sirve(Version(1, 0)));
        assert!(!Version(1, 0).sirve(Version(1, 1)));
        assert!(!Version(2, 0).sirve(Version(1, 0)));
        assert!(!Version(1, 9).sirve(Version(2, 0)));
        assert_eq!(Version::leer(Some(&json!([1, 2]))), Some(Version(1, 2)));
        for mala in [json!([1]), json!([1, 2, 3]), json!("1.0"), json!([-1, 0]), json!([4294967296u64, 0])] {
            assert_eq!(Version::leer(Some(&mala)), None, "{mala}");
        }
    }

    #[test]
    fn anuncios() {
        let bueno = json!({"contrato":[1,7],"mod":"a","datos":[{"tipo":"x:y","version":[1,0]}],"escucha":["x:z"]});
        let a = anuncio(bueno).unwrap();
        assert_eq!(a.datos, vec![("x:y".to_owned(), Version(1, 0))]);
        assert!(a.servicios.is_empty());
        assert!(leer_anuncio("a", "{mal").unwrap_err().contains("JSON"));
        assert!(anuncio(json!({"contrato":[2,0],"mod":"a"})).unwrap_err().contains("2.0"));
        assert!(anuncio(json!({"mod":"a"})).is_err());
        assert!(anuncio(json!({"contrato":[1,0],"mod":"otro"})).is_err());
        assert!(anuncio(json!({"contrato":[1,0],"mod":"a","datos":5})).is_err());
        assert!(anuncio(json!({"contrato":[1,0],"mod":"a","datos":[{"tipo":"sin","version":[1,0]}]})).is_err());
        assert!(anuncio(json!({"contrato":[1,0],"mod":"a","servicios":[{"nombre":"a:f","version":[1,0]}]})).is_err());
    }

    fn e(origen: &str, id: &str) -> Entrada {
        Entrada { origen: origen.into(), id: id.into(), valor: Value::Null }
    }

    #[test]
    fn orden_no_depende_de_la_entrada() {
        let exc = Excepciones::default();
        let mut uno = vec![e("b", "m"), e("a", "m"), e("z", "a")];
        let mut dos = vec![e("z", "a"), e("a", "m"), e("b", "m")];
        ordenar(&mut uno, &exc);
        ordenar(&mut dos, &exc);
        assert_eq!(uno, dos);
        assert_eq!(uno, vec![e("z", "a"), e("a", "m"), e("b", "m")]);
        let mut con = Excepciones::default();
        con.sumar(r#"{"preferencia":["b"]}"#).unwrap();
        ordenar(&mut uno, &con);
        assert_eq!(uno, vec![e("z", "a"), e("b", "m"), e("a", "m")]);
    }

    #[test]
    fn entradas() {
        assert_eq!(leer_entradas("o", &json!([{"id":"i","valor":1}])).unwrap().len(), 1);
        assert!(leer_entradas("o", &json!({})).is_err());
        assert!(leer_entradas("o", &json!([{"valor":1}])).is_err());
        assert!(leer_entradas("o", &json!([{"id":"i"},{"id":"i"}])).is_err());
    }

    #[test]
    fn excepciones() {
        let mut x = Excepciones::default();
        x.sumar(r#"{"mods":["m"],"tipos":["t:t"]}"#).unwrap();
        x.sumar(r#"{"entradas":[{"tipo":"t:u","id":"i","origen":"o"},{"tipo":"t:u","id":"j"}]}"#).unwrap();
        assert!(x.apaga_mod("m") && !x.apaga_mod("n"));
        assert!(x.apaga_tipo("t:t") && !x.apaga_tipo("t:u"));
        assert!(x.apaga_entrada("t:u", &e("o", "i")));
        assert!(!x.apaga_entrada("t:u", &e("p", "i")));
        assert!(!x.apaga_entrada("t:v", &e("o", "i")));
        assert!(x.apaga_entrada("t:u", &e("p", "j")));
        x.sumar(r#"{"etiquetas":["a:b"],"objetos":["m:o"]}"#).unwrap();
        assert_eq!(x.apagados(), (["m".to_owned()].into(), ["a:b".to_owned()].into(), ["m:o".to_owned()].into()));
        let antes = x.clone();
        for mal in ["x", "[]", r#"{"mod":["m"]}"#, r#"{"mods":["n"],"tipos":[3]}"#, r#"{"entradas":[{"id":"i"}]}"#] {
            assert!(x.sumar(mal).is_err(), "{mal}");
        }
        assert_eq!(x, antes);
    }

    #[test]
    fn profundidad() {
        let abiertas: Vec<Nivel> = (0..PROFUNDIDAD).map(|_| Nivel::abrir().unwrap()).collect();
        assert!(Nivel::abrir().is_err());
        drop(abiertas);
        assert!(Nivel::abrir().is_ok());
        let _ = std::panic::catch_unwind(|| {
            let _n = Nivel::abrir().unwrap();
            panic!("x");
        });
        let todas: Vec<Nivel> = (0..PROFUNDIDAD).map(|_| Nivel::abrir().unwrap()).collect();
        assert_eq!(todas.len() as u32, PROFUNDIDAD);
    }

    #[test]
    fn llamadas_por_peticion() {
        let una = || Nivel::abrir().map(drop);
        // Sin nada abierto, cada llamada es su propia petición.
        for _ in 0..LLAMADAS * 2 {
            una().unwrap();
        }
        // Dentro de una petición cuentan todas, en anchura y en profundidad.
        let peticion = Peticion::abrir();
        {
            let _fuera = Nivel::abrir().unwrap();
            let dentro = Peticion::abrir();
            for _ in 1..LLAMADAS {
                una().unwrap();
            }
            drop(dentro);
        }
        assert!(una().unwrap_err().contains("1000 llamadas"));
        assert!(una().is_err());
        drop(peticion);
        una().unwrap();
        // Un panic también cierra la petición.
        let _ = std::panic::catch_unwind(|| {
            let _p = Peticion::abrir();
            for _ in 0..LLAMADAS {
                Nivel::abrir().map(drop).unwrap();
            }
            panic!("x");
        });
        let _p = Peticion::abrir();
        for _ in 0..LLAMADAS {
            una().unwrap();
        }
        assert!(una().is_err());
        // Deshacer cabe siempre, una sola llamada, y no renueva el límite.
        con_una_llamada_mas(|| {
            una().unwrap();
            assert!(una().is_err());
        });
        assert!(una().is_err());
    }
}
