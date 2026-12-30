//! Lo que la pantalla hace con el texto que manda el servidor. Sin nada del juego.

/// Lo más que se acepta juntar, por si el servidor miente.
const TOPE: usize = 2_000_000;

/// Bytes por trozo: el juego no deja mandar un texto de más de 4096.
const TROZO: usize = 4000;

/// El texto en trozos que el juego deja mandar.
pub fn trocear(texto: &str) -> Vec<&str> {
    let mut trozos = Vec::new();
    let mut queda = texto;
    while !queda.is_empty() {
        let (trozo, resto) = queda.split_at(queda.floor_char_boundary(TROZO));
        trozos.push(trozo);
        queda = resto;
    }
    trozos
}

/// Lo que va llegando a trozos y lo último completo.
pub struct Llegado {
    a_medias: String,
    pub completo: String,
}

impl Llegado {
    pub const fn nuevo() -> Self {
        Self { a_medias: String::new(), completo: String::new() }
    }

    pub fn llegar(&mut self, primero: bool, ultimo: bool, textos: &[String]) {
        if primero {
            self.a_medias.clear();
        }
        if self.a_medias.len() + textos.iter().map(String::len).sum::<usize>() > TOPE {
            return;
        }
        self.a_medias.extend(textos.iter().map(String::as_str));
        if ultimo {
            self.completo = std::mem::take(&mut self.a_medias);
        }
    }
}

/// Cambia cada «⟦clase:mod:id⟧» por su nombre, o por su id si no tiene.
pub fn con_nombres(texto: &str, nombre: &dyn Fn(&str, &str) -> Option<String>) -> String {
    let mut sale = String::new();
    let mut queda = texto;
    while let Some((antes, resto)) = queda.split_once('⟦') {
        let Some((marca, despues)) = resto.split_once('⟧') else { break };
        let (clase, id) = marca.split_once(':').unwrap_or(("", marca));
        match [" de ", " of "].iter().find_map(|d| Some((antes.strip_suffix(d)?, d))) {
            Some((cuanto, de)) if clase == "fluido" => sale += &format!("{cuanto} mB{de}"),
            _ => sale += antes,
        }
        sale += &nombre(clase, id).unwrap_or_else(|| id.to_owned());
        queda = despues;
    }
    sale + queda
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nombres_en_su_idioma() {
        let n = |c: &str, id: &str| (c == "fluido").then(|| format!("Lava<{id}>"));
        assert_eq!(
            con_nombres("Cambia 100 de ⟦fluido:a:lava⟧ por 5 de ⟦objeto:a:palo⟧.", &n),
            "Cambia 100 mB de Lava<a:lava> por 5 de a:palo."
        );
        assert_eq!(con_nombres("turns 100 of ⟦fluido:a:lava⟧ into", &n), "turns 100 mB of Lava<a:lava> into");
        assert_eq!(con_nombres("sin marcas ⟦rota", &n), "sin marcas ⟦rota");
    }

    #[test]
    fn trozos_en_orden() {
        let mut l = Llegado::nuevo();
        l.llegar(true, false, &["medio perdido".to_owned()]);
        l.llegar(true, false, &["a".to_owned(), "b".to_owned()]);
        assert_eq!(l.completo, "");
        l.llegar(false, true, &["cd".to_owned()]);
        assert_eq!(l.completo, "abcd");
    }

    #[test]
    fn un_texto_largo_cabe_y_llega_entero() {
        // Letras de uno, dos y tres bytes: el corte no puede caer en medio de una.
        let largo = "aé⟦".repeat(3000);
        let trozos = trocear(&largo);
        assert!(trozos.len() > 4 && trozos.iter().all(|t| t.len() <= 4096));
        assert_eq!(trozos.concat(), largo);
        assert_eq!(trocear("corto"), ["corto"]);
    }
}
