//! La marca del final que la app puso en su prompt: si un texto termina con ella, y el texto sin ella.

use crate::Text;

/// Lo que una página pone alrededor de un texto al darle formato, o lo que queda de ese formato en Markdown.
const FORMATO: &str = "*_`~#|\\";
/// Lo que puede haber antes de la marca en su misma línea sin ser parte de la respuesta: una cita, una viñeta, un título.
const COMIENZO: &str = "#>*+-_`~|\\";

fn es(u: u16, de: &str) -> bool {
    char::from_u32(u.into()).is_some_and(|c| de.contains(c))
}

/// Un espacio o salto, también los que no se ven (ancho cero).
fn blanco(u: u16) -> bool {
    char::from_u32(u.into()).is_some_and(char::is_whitespace)
        || [0x200B, 0x200C, 0x200D, 0x2060, 0xFEFF].contains(&u)
}

fn sin_final(t: &[u16], sobra: impl Fn(u16) -> bool) -> &[u16] {
    &t[..t.iter().rposition(|&u| !sobra(u)).map_or(0, |i| i + 1)]
}

/// Dos letras de la misma palabra: «BACKEND», y no «ListoFIN», que son dos tramos que la página pegó, ni «答案FIN».
fn misma_palabra(a: u16, b: u16) -> bool {
    let (Some(a), Some(b)) = (char::from_u32(a.into()), char::from_u32(b.into())) else {
        return false;
    };
    [char::is_lowercase, char::is_uppercase, char::is_numeric]
        .iter()
        .any(|clase| clase(a) && clase(b))
}

/// Dónde empieza la marca, si `t` termina justo con ella y no es el final de una palabra («BACKEND» con «END»). Los espacios no cuentan, y tampoco la barra con la que Markdown
/// escapa un signo.
fn donde(t: &[u16], marca: &[u16]) -> Option<usize> {
    let mut i = t.len();
    for &m in marca.iter().rev().filter(|&&u| !blanco(u)) {
        loop {
            i = i.checked_sub(1)?;
            if t[i] == m {
                break;
            }
            if i + 1 == t.len() || !blanco(t[i]) && t[i] != u16::from(b'\\') {
                return None;
            }
        }
    }
    let en_palabra = i > 0 && i < t.len() && misma_palabra(t[i - 1], t[i]);
    (i < t.len() && !en_palabra).then_some(i)
}

/// El texto sin la marca con la que termina; None si no termina con ella. Una marca sin letras ni números no se busca.
pub(crate) fn sin_marca(texto: &Text, marca: &Text) -> Option<Text> {
    let marca = marca.to_utf16();
    let sobra = |u| blanco(u) || es(u, FORMATO);
    // «**FIN**» llega como «FIN» cuando la página lo pone en negrita.
    let nucleo = sin_final(&marca, sobra);
    let nucleo = &nucleo[nucleo.iter().position(|&u| !sobra(u))?..];
    if !String::from_utf16_lossy(nucleo).contains(char::is_alphanumeric) {
        return None;
    }
    let t = texto.to_utf16();
    // Tal como se pidió, antes que sin su formato; y cada vez con un signo menos al final.
    let (inicio, fin) = [&marca[..], nucleo].into_iter().find_map(|m| {
        let mut fin = sin_final(&t, blanco).len();
        loop {
            if let Some(i) = donde(&t[..fin], m) {
                return Some((i, fin));
            }
            fin = fin.checked_sub(1).filter(|&f| sobra(t[f]))?;
        }
    })?;
    // El formato que envolvía solo a la marca se va con ella; el que abrió antes se cierra igual.
    let cierre = sin_final(&t[fin..], blanco);
    let signos: Vec<u16> = cierre.iter().copied().filter(|&u| !blanco(u)).collect();
    let linea = t[..inicio]
        .iter()
        .rposition(|&u| u == 10)
        .map_or(0, |i| i + 1);
    let comienzo = &t[linea..inicio];
    // Con dos bordes ya hay una celda de la respuesta en la línea.
    let celdas = comienzo.iter().filter(|&&u| u == u16::from(b'|')).count() > 1;
    let suyo = !celdas && comienzo.iter().all(|&u| blanco(u) || es(u, COMIENZO));
    let antes = if suyo && !comienzo.is_empty() {
        &t[..linea]
    } else {
        &t[..inicio]
    };
    let solo_suyo = antes.len() == linea && linea < inicio;
    let antes = sin_final(antes, blanco);
    let queda = match antes.strip_suffix(&signos[..]) {
        _ if signos.is_empty() || solo_suyo => antes.to_vec(),
        // Una celda de tabla no envuelve a la marca: su borde es de la respuesta.
        Some(a) if !signos.contains(&u16::from(b'|')) => sin_final(a, blanco).to_vec(),
        _ => [antes, cierre].concat(),
    };
    Some(Text::from_utf16(&queda))
}

/// El texto de un mensaje al que le sigue un canvas: sin la marca con la que termina el mensaje, que mide `hasta`.
pub(crate) fn sin_marca_del_mensaje(texto: Text, marca: &Text, hasta: Option<usize>) -> Text {
    let t = texto.to_utf16();
    let Some((mensaje, resto)) = hasta.and_then(|n| t.split_at_checked(n)) else {
        return texto;
    };
    let Some(mensaje) = sin_marca(&Text::from_utf16(mensaje), marca) else {
        return texto;
    };
    Text::from_utf16(&[mensaje.to_utf16(), resto.to_vec()].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_marca_del_mensaje_sale_aunque_despues_venga_un_canvas() {
        let quita = |texto: &str, hasta: usize| {
            let t = sin_marca_del_mensaje(texto.into(), &"[[FIN]]".into(), Some(hasta));
            t.to_string_lossy().into_owned()
        };
        let mensaje = "Está [[FIN]] aquí 🙂.\n[[FIN]]\n";
        let junto = format!("{mensaje}\n\nLienzo");
        assert_eq!(
            quita(&junto, mensaje.encode_utf16().count()),
            "Está [[FIN]] aquí 🙂.\n\nLienzo"
        );
        // Sin la marca al final del mensaje, o con un largo que no es, queda igual.
        assert_eq!(quita(&junto, 4), junto);
        assert_eq!(quita(&junto, 999), junto);
    }

    fn quita(texto: &str, marca: &str) -> Option<String> {
        sin_marca(&texto.into(), &marca.into()).map(|t| t.to_string_lossy().into_owned())
    }

    #[test]
    fn la_marca_se_quita_solo_del_final() {
        for (texto, marca, queda) in [
            ("Hola.\n\n[[FIN]]\n", "[[FIN]]", Some("Hola.")),
            ("Hola. [[FIN]]\u{200b} \u{a0}", " [[FIN]] ", Some("Hola.")),
            // La página partió la marca en dos líneas.
            (
                "Hola.\n[[FIN DE\nRESPUESTA]]",
                "[[FIN DE RESPUESTA]]",
                Some("Hola."),
            ),
            ("[[FIN]]", "[[FIN]]", Some("")),
            ("[[FIN]] y sigue", "[[FIN]]", None),
            ("Termina con [[FIN]].", "[[FIN]]", None),
            ("Hola.", "[[FIN]]", None),
            ("IN]]", "[[FIN]]", None),
            ("", "[[FIN]]", None),
            ("Hola.", "", None),
            ("Hola ***", "***", None),
            // El final de una palabra no es la marca.
            ("Corrige el BACKEND", "END", None),
            ("Un DELFIN", "**FIN**", None),
            ("el delfin", "fin", None),
            ("Son 1234", "34", None),
            ("ListoFIN", "FIN", Some("Listo")),
            ("答案是四FIN", "FIN", Some("答案是四")),
            ("好的完", "完", Some("好的")),
            // Solo la última de dos.
            ("a [[FIN]] b [[FIN]]", "[[FIN]]", Some("a [[FIN]] b")),
            ("Son 42 FIN", "FIN", Some("Son 42")),
            ("42 FIN", "FIN", Some("42")),
        ] {
            assert_eq!(quita(texto, marca).as_deref(), queda, "{texto:?} {marca:?}");
        }
    }

    #[test]
    fn el_formato_de_la_marca_se_va_con_ella_y_el_de_la_respuesta_queda() {
        for (texto, marca, queda) in [
            ("Hola.\n\n**[[FIN]]**", "[[FIN]]", "Hola."),
            ("Hola **[[FIN]]**", "[[FIN]]", "Hola"),
            ("Hola.\n\n\\[\\[FIN\\]\\]", "[[FIN]]", "Hola."),
            ("Hola.\n\nFIN", "**FIN**", "Hola."),
            ("Hola.\n\n**FIN**", "**FIN**", "Hola."),
            ("Hola.\n\n### FIN", "### FIN", "Hola."),
            ("Hola.\n\n<<FIN>>", "<<FIN>>", "Hola."),
            ("Hola.\n\n> FIN", "FIN", "Hola."),
            ("- uno\n- FIN", "FIN", "- uno"),
            ("Hola.\n\n---\n\nFIN", "FIN", "Hola.\n\n---"),
            ("Hola.\n\n```\nFIN\n```", "FIN", "Hola."),
            ("```js\nx\nFIN\n```", "FIN", "```js\nx\n```"),
            ("```\nx\n```\n\nFIN", "FIN", "```\nx\n```"),
            ("**Importante FIN**", "FIN", "**Importante**"),
            ("| a | FIN |", "FIN", "| a | |"),
            ("| a |\n| --- |\n| - | FIN", "FIN", "| a |\n| --- |\n| - |"),
        ] {
            assert_eq!(quita(texto, marca).as_deref(), Some(queda), "{texto:?}");
        }
    }

    #[test]
    fn un_surrogate_suelto_se_conserva() {
        let t = Text::from_utf16(&[0xD800, 0x20, 0x46, 0x49, 0x4E]);
        assert_eq!(
            sin_marca(&t, &"FIN".into()).map(|t| t.to_utf16()),
            Some(vec![0xD800])
        );
    }
}
