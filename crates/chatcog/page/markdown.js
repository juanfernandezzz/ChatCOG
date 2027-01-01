"use strict";
// Un nodo de la respuesta como Markdown. Lo usan pagina.js y el lector del informe en un iframe, que corre en otro documento.
// Solo lee el nodo que recibe: la copia que ya hizo quien lo llama, sin lo que la descripción excluye.
window.__chatcogMarkdown ??= (() => {
    const MARCAS = { STRONG: "**", B: "**", EM: "*", I: "*", DEL: "~~", S: "~~" };
    const BLOQUES = new Set("P DIV SECTION ARTICLE HEADER FOOTER MAIN ASIDE NAV FIGURE FIGCAPTION DETAILS SUMMARY DL DT DD FIELDSET FORM ADDRESS".split(" "));
    const CON_BLOQUES = "p, div, li, pre, table, blockquote, h1, h2, h3, h4, h5, h6";
    // «10<sup>-3</sup>»: Markdown no tiene otra forma, y así no se pega al número de al lado.
    const INDICES = { SUP: "sup", SUB: "sub" };
    // En el texto de un enlace: lo escapado, el código y cada corchete suelto.
    const APARTE = /\\[^]|(`+)[^]*?\1(?!`)|[[\]]/g;
    const INDICES_MATHML = { msup: ["sup"], msub: ["sub"], msubsup: ["sub", "sup"] };
    // Los saltos que esperan a que haya algo más que escribir, del más débil al más fuerte.
    const LINEA = 1, CORTE = 2, PARRAFO = 3;
    // Solo lo que Markdown leería como otra cosa: un signo suelto entre espacios o dentro de una palabra queda como está.
    function escapar(t, alComienzo) {
        // Casi ningún texto los lleva, y mirarlo una vez cuesta menos que las dos búsquedas.
        if (/[\\`~\]<&*_]/.test(t))
            t = t.replace(/\\(?=[!-/:-@[-`{-~])/g, "\\\\")
                .replace(/`|~~|\](?=\()|<(?=[a-z/!?])|&(?=#?\w+;)|(?<!\s)\*|\*(?!\s)|(?<![\p{L}\p{N}])_(?!\s)|(?<!\s)_(?![\p{L}\p{N}])/giu, "\\$&");
        return alComienzo ? t.replace(/^(?:#{1,6}(?=\s|$)|[-+*](?=\s|$)|>|(?:-+|=+)$)/, "\\$&").replace(/^(\d{1,9})([.)])(?=\s|$)/, "$1\\$2") : t;
    }
    class Salida {
        partes = [];
        prefijo = "";
        salto = 0;
        espacio = false;
        // Nada escrito todavía en este párrafo, punto de lista o cita: lo que viene no necesita un salto antes.
        vacio = true;
        enItem = false;
        // Las marcas abiertas, y de ellas, las que todavía no se escribieron.
        puestas = [];
        porPoner = 0;
        cerrada = null;
        // `corte` es lo que reemplaza a un salto en lo que va en una sola línea (un título, una celda, un enlace).
        constructor(corte = null) {
            this.corte = corte;
        }
        saltar(n) {
            if (!this.vacio)
                this.salto = Math.max(this.salto, this.puestas.length ? Math.min(n, CORTE) : n);
        }
        preparar() {
            if (this.salto && this.corte !== null) {
                this.espacio = this.salto === LINEA || this.corte === " ";
                if (!this.espacio)
                    this.partes.push(this.corte);
            }
            else if (this.salto) {
                const antes = this.salto === PARRAFO ? `\n${this.prefijo.trimEnd()}` : this.salto === CORTE ? "  " : "";
                this.partes.push(`${antes}\n${this.prefijo}`);
                this.espacio = false;
            }
            if (this.espacio && !this.vacio)
                this.partes.push(" ");
            if (this.salto || this.espacio)
                this.cerrada = null;
            this.salto = 0;
            this.espacio = this.vacio = false;
            for (; this.porPoner > 0; this.porPoner--) {
                const m = this.puestas[this.puestas.length - this.porPoner];
                // «**a****b**» no es negrita: dos tramos pegados son uno.
                if (this.cerrada === m)
                    this.partes.pop();
                else
                    this.partes.push(m);
                this.cerrada = null;
            }
            this.cerrada = null;
        }
        crudo(t) {
            if (!t)
                return;
            this.preparar();
            this.partes.push(t);
        }
        // Varias líneas que van tal cual, cada una con el prefijo de la lista o la cita donde están.
        bloque(t) {
            this.saltar(PARRAFO);
            this.crudo(t.replaceAll("\n", `\n${this.prefijo}`));
            this.saltar(PARRAFO);
        }
        texto(t) {
            // Un salto en el texto se queda: hay páginas que muestran así las líneas de la respuesta.
            const conTexto = t.trim() !== "";
            let seguidos = 0;
            t.split("\n").forEach((linea, i) => {
                if (i > 0)
                    this.saltar(conTexto && ++seguidos > 1 ? PARRAFO : LINEA);
                const limpia = linea.replace(/[ \t\r\f]+/g, " ");
                const dentro = limpia.trim();
                if (dentro === "") {
                    this.espacio ||= limpia !== "";
                    return;
                }
                seguidos = 0;
                this.espacio ||= limpia.startsWith(" ");
                this.crudo(escapar(limpia.replace(/^ | $/g, ""), this.corte === null && (this.vacio || this.salto > 0)));
                this.espacio = limpia.endsWith(" ");
            });
        }
        abrir(m) {
            this.puestas.push(m);
            this.porPoner++;
        }
        cerrar() {
            const m = this.puestas.pop();
            if (this.porPoner > 0) {
                this.porPoner--;
                return;
            }
            // El espacio y el salto del final quedan fuera de la marca.
            this.partes.push(m);
            this.cerrada = m;
        }
        // Lo que va dentro de un punto de lista o de una cita.
        dentro(marca, prefijo, escribir) {
            this.crudo(marca);
            const antes = this.prefijo;
            this.prefijo += prefijo;
            this.vacio = true;
            escribir();
            this.prefijo = antes;
            this.vacio = false;
            this.espacio = false;
        }
    }
    // Uno por uno: recorrer childNodes, que es una lista viva, cuesta el doble.
    function dentroDe(s, el) {
        for (let h = el.firstChild; h; h = h.nextSibling)
            recorrer(s, h);
    }
    function enLinea(el, corte, puestas = [], visitar = dentroDe) {
        const s = new Salida(corte);
        s.heredadas = puestas;
        visitar(s, el);
        return s.partes.join("").trim();
    }
    const sinTexto = (el) => (el.textContent ?? "").trim() === "";
    // El código con sus líneas: hay páginas que ponen cada una en su bloque.
    function lineas(nodo) {
        if (!nodo.querySelector("br, div, p"))
            return nodo.textContent ?? "";
        let t = "";
        const ver = (n) => {
            if (n.nodeType === Node.TEXT_NODE)
                t += n.data;
            else if (n.tagName === "BR")
                t += "\n";
            else {
                n.childNodes.forEach(ver);
                if ((n.tagName === "DIV" || n.tagName === "P") && !t.endsWith("\n"))
                    t += "\n";
            }
        };
        nodo.childNodes.forEach(ver);
        return t;
    }
    function cerco(t, minimo) {
        const largos = (t.match(/`+/g) ?? []).map((c) => c.length);
        return "`".repeat(Math.max(minimo, ...largos.map((n) => n + 1)));
    }
    function codigoEnLinea(t) {
        t = t.replace(/\s*\n\s*/g, " ");
        // Un acento suelto adentro pide un cerco de otro largo, y uno en la orilla, un espacio.
        const c = t.includes("`") ? cerco(t, 1) : "`";
        const aire = /^`|`$/.test(t) ? " " : "";
        return c + aire + t + aire + c;
    }
    function lenguaje(...nodos) {
        for (const n of nodos) {
            const l = n?.getAttribute?.("data-language") || n?.getAttribute?.("data-lang") || /(?:^|\s)lang(?:uage)?-([^\s:{]+)/.exec(n?.getAttribute?.("class") ?? "")?.[1];
            if (l)
                return l.trim().split(/\s/)[0];
        }
        return "";
    }
    // Un <pre> trae a veces el nombre del lenguaje y el botón de copiar junto al código: si hay un <code>, el código es ese.
    function bloqueDeCodigo(el) {
        const propio = [...el.childNodes].some((n) => n.nodeType === Node.TEXT_NODE && n.data.trim() !== "");
        const codigos = propio ? [] : [...el.querySelectorAll("code, .cm-content")].filter((c, _, todos) => !todos.some((o) => o !== c && o.contains(c)));
        const t = (codigos.length ? codigos.map(lineas).join("\n") : lineas(el)).replace(/\n+$/, "");
        return { t, l: lenguaje(codigos[0], el, el.parentElement) };
    }
    // Un <code> de varias líneas es un bloque aunque no esté en un <pre>. En medio de una frase, un salto sin <br> es un espacio.
    function enBloque(s, el) {
        return s.corte === null && s.puestas.length === 0 && /\S\s*\n\s*\S/.test(lineas(el))
            && (!!el.querySelector("br") || lenguaje(el) !== "" || /^(pre|break)/.test(el.style.whiteSpace)
                || ![...el.parentNode?.childNodes ?? []].some((n) => n.nodeType === Node.TEXT_NODE && n.data.trim() !== ""));
    }
    function tabla(s, el) {
        const filas = [];
        // Cuántas filas más ocupa la celda de arriba en cada columna.
        const ocupa = [];
        for (const fila of el.rows) {
            const f = [];
            const saltarOcupadas = () => {
                for (; ocupa[f.length] > 0; f.push(""))
                    ocupa[f.length]--;
            };
            for (const celda of fila.cells) {
                saltarOcupadas();
                for (let i = 0; i < Math.min(celda.colSpan, 1000); i++) {
                    ocupa[f.length] = celda.rowSpan - 1;
                    f.push(i > 0 ? "" : enLinea(celda, "<br>").replace(/\|/g, "\\|"));
                }
            }
            saltarOcupadas();
            filas.push(f);
        }
        const ancho = Math.max(0, ...filas.map((f) => f.length));
        if (ancho === 0)
            return;
        // Markdown pide un encabezado: una tabla que no tiene lleva uno vacío.
        if (!el.tHead && ![...el.rows[0].cells].every((c) => c.tagName === "TH"))
            filas.unshift([]);
        if (el.caption)
            s.bloque(enLinea(el.caption, " "));
        const fila = (f) => `| ${Array.from({ length: ancho }, (_, i) => f[i] ?? "").join(" | ")} |`;
        s.bloque([fila(filas[0]), fila(Array(ancho).fill("---")), ...filas.slice(1).map(fila)].join("\n"));
    }
    function lista(s, el) {
        const numerada = el.tagName === "OL";
        let n = numerada ? el.start : 0;
        s.saltar(s.enItem ? LINEA : PARRAFO);
        const fuera = s.enItem;
        for (const hijo of el.childNodes) {
            if (hijo.tagName !== "LI") {
                recorrer(s, hijo);
                continue;
            }
            if (numerada && hijo.hasAttribute("value"))
                n = hijo.value;
            const marca = numerada ? `${n++}. ` : "- ";
            if (sinTexto(hijo))
                continue;
            s.saltar(LINEA);
            s.enItem = true;
            s.dentro(marca, " ".repeat(marca.length), () => dentroDe(s, hijo));
            s.enItem = fuera;
            s.salto = LINEA;
        }
        s.saltar(PARRAFO);
    }
    // La fórmula como la escribió la IA: KaTeX y MathML la guardan junto a la que se ve, donde x² se lee «x2».
    // shortcut: sin esa anotación, de MathML salen los índices y las fracciones, y lo demás es texto corrido; si un proveedor da
    // las fórmulas así, leer lo que le falte.
    function formula(s, el) {
        const tex = el.querySelector('annotation[encoding="application/x-tex"]')?.textContent?.trim();
        if (!tex)
            return false;
        if (el.matches(".katex-display, [display=block]") && s.corte === null)
            s.bloque(`$$\n${tex}\n$$`);
        else
            s.crudo(`$${tex.replace(/\s+/g, " ")}$`);
        return true;
    }
    function indice(s, clase, el, visitar) {
        const t = enLinea(el, " ", [], visitar);
        if (t)
            s.crudo(`<${clase}>${t}</${clase}>`);
    }
    function recorrer(s, el) {
        if (el.nodeType === Node.TEXT_NODE)
            return s.texto(el.data);
        if (el.nodeType !== Node.ELEMENT_NODE)
            return;
        const tag = el.tagName;
        const hijos = () => dentroDe(s, el);
        const marca = MARCAS[tag];
        const clase = el.getAttribute("class") ?? "";
        if ((tag === "math" || clase.includes("katex")) && el.matches("math, .katex, .katex-display") && formula(s, el))
            return;
        if (INDICES[tag])
            indice(s, INDICES[tag], el);
        else if (INDICES_MATHML[tag]) {
            const [base, ...otros] = el.children;
            if (base)
                recorrer(s, base);
            otros.forEach((h, i) => indice(s, INDICES_MATHML[tag][i], h, recorrer));
        }
        // Un medio es «1/2», no «12».
        else if (tag === "mfrac") {
            // «1 1/2», no «11/2».
            s.espacio ||= /\d$/.test(s.partes.at(-1) ?? "");
            const partes = Array.from(el.children, (h) => enLinea(h, " ", [], recorrer));
            s.crudo(partes.map((p) => /^[\p{L}\p{N}.,]*$/u.test(p) ? p : `(${p})`).join("/"));
        }
        else if (marca) {
            if (s.puestas.includes(marca) || s.heredadas?.includes(marca) || el.firstElementChild && el.querySelector(CON_BLOQUES))
                return hijos();
            s.abrir(marca);
            hijos();
            s.cerrar();
        }
        else if (tag === "A") {
            let t = ["http:", "https:", "mailto:"].includes(el.protocol) ? enLinea(el, " ", s.puestas) : "";
            if (!t)
                return hijos();
            // Un corchete sin su pareja cortaría el enlace; los del código y los ya escapados no cuentan.
            if (/[[\]]/.test(t.replace(APARTE, (m) => m === "[" || m === "]" ? m : "").replace(/\[[^[\]]*\]/g, "")))
                t = t.replace(APARTE, (m) => m === "[" || m === "]" ? `\\${m}` : m);
            s.crudo(`[${t}](${/[()]/.test(el.href) ? `<${el.href}>` : el.href})`);
        }
        else if (tag === "PRE" || /\bcm-content\b/.test(clase) || tag === "CODE" && enBloque(s, el)) {
            const { t, l } = bloqueDeCodigo(el);
            if (t.trim() === "")
                return;
            if (s.corte !== null)
                return s.crudo(codigoEnLinea(t));
            const c = cerco(t, 3);
            s.bloque(`${c}${l}\n${t}\n${c}`);
        }
        else if (tag === "CODE" || tag === "KBD" || tag === "SAMP") {
            if (!sinTexto(el))
                s.crudo(codigoEnLinea(lineas(el)));
        }
        else if (tag === "BR")
            s.saltar(s.salto === CORTE ? PARRAFO : CORTE);
        else if (s.corte !== null) {
            const bloque = BLOQUES.has(tag) || /^(?:H[1-6]|LI|UL|OL|TR|TD|TH|TABLE|BLOCKQUOTE|HR)$/.test(tag);
            if (bloque)
                s.saltar(PARRAFO);
            hijos();
            if (bloque)
                s.saltar(PARRAFO);
        }
        else if (/^H[1-6]$/.test(tag)) {
            const t = enLinea(el, " ");
            if (t)
                s.bloque(`${"#".repeat(Number(tag[1]))} ${t}`);
        }
        else if (tag === "UL" || tag === "OL")
            lista(s, el);
        else if (tag === "TABLE")
            tabla(s, el);
        else if (tag === "HR")
            s.bloque("---");
        else if (tag === "BLOCKQUOTE") {
            if (sinTexto(el))
                return;
            s.saltar(PARRAFO);
            s.dentro("> ", "> ", hijos);
            s.salto = PARRAFO;
        }
        else if (BLOQUES.has(tag) || tag === "LI") {
            s.saltar(PARRAFO);
            hijos();
            s.saltar(PARRAFO);
        }
        else
            hijos();
    }
    // null si no se pudo: el Markdown es un agregado, y sin él la respuesta se lee igual.
    return (raiz) => {
        try {
            const s = new Salida();
            recorrer(s, raiz);
            return s.partes.join("");
        }
        catch {
            return null;
        }
    };
})();
