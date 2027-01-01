"use strict";
// Todo va en una función: ningún nombre de aquí choca con uno de la página.
(() => {
if (window.__chatcog)
    return;
const dormir = (ms) => new Promise((r) => setTimeout(r, ms));
// El motor ya dejó de esperar este pedido: nada de lo que falta se hace. `vence`, en milisegundos de Date.now, puede faltar.
function siSigue(vence) {
    if (vence && Date.now() >= vence)
        throw new Error("expired");
}
function buscar(selector) {
    try {
        return document.querySelector(selector);
    }
    catch {
        return null;
    }
}
function buscarTodos(selector) {
    if (!selector)
        return [];
    try {
        return Array.from(document.querySelectorAll(selector));
    }
    catch {
        return [];
    }
}
async function esperarElemento(selector, ms) {
    const hasta = Date.now() + ms;
    for (;;) {
        const el = buscar(selector);
        if (el)
            return el;
        if (Date.now() > hasta)
            return null;
        await dormir(120);
    }
}
function estaGenerando(spec) {
    return spec.completion.kind === "element-gone" ? buscar(spec.completion.selector) !== null : null;
}
function leerTexto(el, tipo) {
    if (tipo === "textarea")
        return el.value ?? "";
    const hijos = Array.from(el.children);
    const esBloque = (h) => /^(P|DIV|H[1-6]|LI|PRE|BLOCKQUOTE)$/.test(h.tagName);
    let t = hijos.length > 0 && hijos.every(esBloque) ? hijos.map((h) => (h.innerText ?? "").replace(/\n$/, "")).join("\n") : el.innerText ?? "";
    // Una pastilla con enlace (hay páginas que convierten las URL) es parte del texto; las demás, no.
    for (const pildora of Array.from(el.querySelectorAll('[contenteditable="false"]')))
        if (!pildora.querySelector("a[href]"))
            t = t.replace(pildora.innerText ?? "", "");
    return t;
}
function tramosDePegado(texto, max) {
    const tramos = [];
    let actual = "";
    for (const [i, linea] of texto.split("\n").entries()) {
        const pieza = i === 0 ? linea : `\n${linea}`;
        if (actual.length > 0 && actual.length + pieza.length > max && linea.length > 0) {
            tramos.push(actual);
            actual = "";
        }
        actual += pieza;
        while (actual.length > max) {
            tramos.push(actual.slice(0, max));
            actual = actual.slice(max);
        }
    }
    if (actual.length > 0)
        tramos.push(actual);
    return tramos;
}
// La invocación de una skill: «/» o «@» y un nombre, seguidos de espacio o salto, solo al comienzo.
function sinInvocaciones(t) {
    let r = t.replace(/^\s+/, "");
    for (let m = /^[/@][\p{Alphabetic}\p{N}][\p{Alphabetic}\p{N}\-_.:]*\s+/u.exec(r); m; m = /^[/@][\p{Alphabetic}\p{N}][\p{Alphabetic}\p{N}\-_.:]*\s+/u.exec(r))
        r = r.slice(m[0].length);
    return r;
}
// `previo` es la invocación que ya estaba en el compositor ("" si estaba vacío): se conserva y el texto va detrás.
async function escribirEnCompositor(el, tipo, texto, escritura, previo) {
    el.focus();
    const conservar = previo !== "";
    if (conservar)
        texto = " " + texto;
    if (tipo === "textarea") {
        const ta = el;
        if (conservar)
            ta.setSelectionRange(ta.value.length, ta.value.length);
        else
            ta.select();
        document.execCommand("insertText", false, texto);
        return;
    }
    const host = el;
    const seleccion = window.getSelection();
    const rango = document.createRange();
    const pildora = host.querySelector('[contenteditable="false"]');
    rango.selectNodeContents(pildora ? (host.lastElementChild ?? host) : host);
    if (pildora || conservar)
        rango.collapse(false);
    seleccion?.removeAllRanges();
    seleccion?.addRange(rango);
    if (escritura === "pegado") {
        if (!pildora && !conservar) {
            document.execCommand("delete", false);
            const inicio = document.createRange();
            inicio.setStart(host.firstElementChild ?? host, 0);
            inicio.collapse(true);
            seleccion?.removeAllRanges();
            seleccion?.addRange(inicio);
        }
        for (const tramo of tramosDePegado(texto, 1000)) {
            const datos = new DataTransfer();
            datos.setData("text/plain", tramo);
            host.dispatchEvent(new ClipboardEvent("paste", { clipboardData: datos, bubbles: true, cancelable: true }));
        }
    }
    else {
        const salto = escritura === "lineaParrafo" ? "insertParagraph" : "insertLineBreak";
        const lineas = texto.split("\n");
        lineas.forEach((linea, i) => {
            if (linea.length > 0)
                document.execCommand("insertText", false, linea);
            if (i < lineas.length - 1)
                document.execCommand(salto, false);
        });
    }
    const hasta = Date.now() + 3000;
    for (;;) {
        const leido = leerTexto(host, tipo);
        if (conservar ? normal(leido) === normal(previo + texto) : leido.trim() === texto.trim())
            return;
        if (Date.now() > hasta)
            return;
        await dormir(100);
    }
}
function normal(t) {
    return t.replace(/\s+/g, " ").trim();
}
// El texto sin espacios, con sus saltos de línea: dos textos con las mismas letras dan lo mismo si no cambió un salto.
function conSaltos(t) {
    return t.trim().replace(/[^\S\n]+/g, "");
}
// Los mensajes de la persona y las respuestas de la IA que hay en el chat.
function cuentas(spec) {
    return { mensajes: buscarTodos(spec.userMessage?.selector).length, respuestas: buscarTodos(spec.assistantMessage?.selector).length };
}
async function escribir(spec, texto, vence) {
    texto = texto.replace(/\r\n?/g, "\n");
    const compositor = await esperarElemento(spec.composer.selector, spec.timeouts?.composerMs ?? 15000);
    siSigue(vence);
    if (!compositor)
        return { ok: false, error: "no-composer", ms: 0, textoFinal: "", caracteresEscritos: texto.length, caracteresPresentes: 0, ...cuentas(spec) };
    const leer = () => leerTexto(compositor, spec.composer.kind);
    const previo = leer();
    const conservar = previo.trim().length > 0 && sinInvocaciones(previo + " ").trim().length === 0;
    if (previo.trim().length > 0 && !conservar) {
        return { ok: false, error: "draft", ms: 0, textoFinal: previo, caracteresEscritos: texto.length, caracteresPresentes: 0, ...cuentas(spec) };
    }
    const t0 = performance.now();
    await escribirEnCompositor(compositor, spec.composer.kind, texto, spec.escritura, conservar ? previo.trim() : "");
    let largoPrevio = -1;
    let quietoDesde = 0;
    for (;;) {
        const largo = leer().length;
        if (largo !== largoPrevio) {
            largoPrevio = largo;
            quietoDesde = performance.now();
        }
        else if (performance.now() - quietoDesde >= 400)
            break;
        if (performance.now() - t0 > 45000)
            break;
        await dormir(120);
    }
    const textoFinal = leer();
    const ms = Math.round(performance.now() - t0);
    // Lo que se compara al enviar, sin la invocación que ya estaba: la persona puede cambiarla después.
    const sinInvocacion = conservar ? sinInvocaciones(textoFinal) : textoFinal;
    const esperado = conservar ? previo.trim() + " " + texto : texto;
    const quedo = { ms, textoFinal, sinInvocacion, saltosCambiados: conSaltos(textoFinal) !== conSaltos(esperado), caracteresEscritos: texto.length, caracteresPresentes: textoFinal.length, ...cuentas(spec) };
    if (normal(textoFinal) !== normal(esperado))
        return { ok: false, error: "text-changed", ...quedo };
    return { ok: true, ...quedo };
}
function leerCompositor(spec) {
    const el = buscar(spec.composer.selector);
    return el ? leerTexto(el, spec.composer.kind) : null;
}
function chatVacio(spec) {
    return buscarTodos(spec.assistantMessage.selector).length === 0 && buscarTodos(spec.userMessage?.selector).length === 0;
}
function ultimoNodoAsistente(spec) {
    const nodos = buscarTodos(spec.assistantMessage.selector);
    return nodos[nodos.length - 1] ?? null;
}
// El código de un nodo que cumple spec.bloquesSvg.selector; "" si no trae ninguno o no se puede decodificar.
function codigoSvg(spec, nodo) {
    const valor = nodo.getAttribute(spec.bloquesSvg.atributo) ?? "";
    if (!valor.startsWith("data:"))
        return valor;
    const coma = valor.indexOf(",");
    if (coma < 0)
        return "";
    try {
        const datos = decodeURIComponent(valor.slice(coma + 1));
        if (!valor.slice(0, coma).endsWith(";base64"))
            return datos;
        return new TextDecoder("utf-8", { fatal: true }).decode(Uint8Array.from(atob(datos), (c) => c.charCodeAt(0)));
    }
    catch {
        return "";
    }
}
// La respuesta sin lo que la descripción excluye, y con el código de cada bloque SVG: de aquí salen el texto y el Markdown.
function copiaDelAsistente(spec, nodo) {
    const copia = nodo.cloneNode(true);
    copia.querySelectorAll("style, script").forEach((n) => n.remove());
    if (spec.bloquesSvg) {
        try {
            for (const n of copia.querySelectorAll(spec.bloquesSvg.selector)) {
                const codigo = codigoSvg(spec, n);
                if (codigo)
                    n.replaceWith(Object.assign(document.createElement("pre"), { className: "language-svg", textContent: codigo }));
            }
        }
        catch {
        }
    }
    for (const selector of spec.assistantMessage.exclude ?? []) {
        try {
            copia.querySelectorAll(selector).forEach((n) => n.remove());
        }
        catch {
        }
    }
    return copia;
}
function textoDelAsistente(spec, nodo) {
    return nodo ? textoEnBloques(copiaDelAsistente(spec, nodo)) : "";
}
// El Markdown va primero: textoEnBloques cambia la copia.
function enDosFormas(copia) {
    const markdown = window.__chatcogMarkdown(copia);
    return { texto: textoEnBloques(copia), markdown };
}
function leerRespuesta(spec, nodo) {
    return enDosFormas(copiaDelAsistente(spec, nodo));
}
const BLOQUES_DE_TEXTO = "p, li, h1, h2, h3, h4, h5, h6, pre, blockquote, tr, div, section, article, table, ul, ol, br, hr";
function textoEnBloques(raiz) {
    for (const celda of Array.from(raiz.querySelectorAll("td, th")))
        celda.after(" | ");
    for (const el of Array.from(raiz.querySelectorAll(BLOQUES_DE_TEXTO)).reverse()) {
        const siguiente = el.nextSibling;
        if (!siguiente || (siguiente.nodeType === Node.TEXT_NODE && /^[ \t]*\n/.test(siguiente.textContent ?? "")))
            continue;
        const propio = el.textContent ?? "";
        if (el.tagName !== "BR" && (propio.trim() === "" || /\n[ \t]*$/.test(propio)))
            continue;
        el.after("\n");
    }
    return raiz.textContent ?? "";
}
function contarEnlacesDeFuente(nodo) {
    let actual = nodo;
    for (let nivel = 0; actual && nivel <= 6; nivel++) {
        const n = actual.querySelectorAll('a[href^="http"]').length;
        if (n > 0)
            return n;
        actual = actual.parentElement;
    }
    return 0;
}
async function leerCanvas(spec, nodo) {
    const c = spec.canvas;
    const mensaje = c && nodo ? nodo.closest(c.mensaje) : null;
    if (!c || !mensaje)
        return null;
    const tarjeta = Array.from(mensaje.querySelectorAll(c.abrir)).pop();
    if (!tarjeta)
        return null;
    const yaAbierto = buscar(c.contenido) !== null;
    try {
        if (!yaAbierto)
            tarjeta.click();
        const hasta = Date.now() + 8000;
        let el = buscar(c.contenido);
        while ((!el || (el.textContent ?? "").length === 0) && Date.now() < hasta) {
            await dormir(150);
            el = buscar(c.contenido);
        }
        if (!el)
            return null;
        const copia = el.cloneNode(true);
        copia.querySelectorAll("style, script").forEach((n) => n.remove());
        return { ...enDosFormas(copia), html: el.outerHTML };
    }
    finally {
        if (!yaAbierto)
            buscar(c.cerrar)?.click();
    }
}
// La última tarjeta que leerArchivos abrió y lo que mostró: si el visor sigue igual, ya es su contenido.
const visor = { tarjeta: null, texto: "" };
async function leerArchivos(spec, nodo, vence) {
    const a = spec.archivos;
    if (!a || !nodo)
        return null;
    const tarjetas = Array.from(nodo.querySelectorAll(a.tarjeta));
    if (tarjetas.length === 0)
        return null;
    const contenido = () => {
        try {
            return buscar(a.iframe)?.contentDocument?.querySelector(a.contenido) ?? null;
        }
        catch {
            return null;
        }
    };
    const texto = (el) => (el.innerText ?? el.textContent ?? "").trim();
    const partes = [];
    const htmls = [];
    let leidos = 0;
    for (const t of tarjetas) {
        siSigue(vence);
        const titulo = (t.querySelector(a.titulo)?.textContent ?? "").trim();
        // Lo que el visor mostraba antes del clic es de otro archivo, salvo que otro documento traiga lo mismo. Si nadie sabe
        // de cuál es, porque lo abrió la persona o la página dibujó de nuevo la tarjeta, es de este cuando 5 s después del
        // clic sigue ahí.
        const previo = contenido();
        const documento = previo?.ownerDocument;
        const anterior = previo ? texto(previo) : "";
        const yaEsta = visor.tarjeta === t && visor.texto === anterior;
        const deOtra = !yaEsta && visor.texto === anterior && visor.tarjeta?.isConnected;
        const desde = Date.now();
        const llego = (el) => el && texto(el).length > 0 && (yaEsta || texto(el) !== anterior || el.ownerDocument !== documento
            || (!deOtra && Date.now() - desde >= 5000));
        t.click();
        const hasta = desde + 15000;
        let el = contenido();
        while (!llego(el) && Date.now() < hasta) {
            await dormir(200);
            el = contenido();
        }
        if (llego(el)) {
            Object.assign(visor, { tarjeta: t, texto: texto(el) });
            partes.push({ titulo, texto: visor.texto });
            htmls.push(el.outerHTML);
            leidos++;
        }
        else {
            partes.push({ titulo, texto: null });
        }
    }
    return { partes, html: htmls.join("\n"), leidos, total: tarjetas.length };
}
// El primer tramo de cada selector de la lista: «.a .b, .c > .d» da «.a» y «.c». Es la convención de sonda.js: ese tramo
// nombra el mensaje, y lo que sigue, una parte suya.
function primerosTramos(selector) {
    const piezas = selector.match(/(?:[^\s>+~,"'[(]|\[(?:"[^"]*"|'[^']*'|[^\]"'])*\]|\((?:[^()]|\([^()]*\))*\))+|,/g) ?? [];
    return piezas.filter((p, i) => p !== "," && (i === 0 || piezas[i - 1] === ","));
}
// La pregunta de una respuesta: el último mensaje de la persona antes de `respuesta`, o el último del chat si es null. Un
// mensaje puede tener varios nodos, y pick dice cuál de ellos; lo que ya trae una respuesta es más que el mensaje.
function leerMensajeUsuario(spec, respuesta) {
    const nodos = buscarTodos(spec.userMessage?.selector);
    const ultimo = nodos.findLast((n) => !respuesta || n.compareDocumentPosition(respuesta) & Node.DOCUMENT_POSITION_FOLLOWING);
    if (!ultimo)
        return null;
    let mensaje = ultimo;
    try {
        const tramos = primerosTramos(spec.userMessage.selector).join(",");
        for (let e = ultimo; e && !e.querySelector(spec.assistantMessage.selector); e = e.parentElement)
            if (e.matches(tramos))
                mensaje = e;
    }
    catch {
    }
    const suyos = nodos.filter((n) => mensaje.contains(n));
    const nodo = spec.userMessage.pick === "first" ? suyos[0] : suyos[suyos.length - 1];
    return (nodo.textContent ?? "").trim() || null;
}
// El último mensaje de la persona, sin mirar pick.
function leerUltimoMensajeUsuario(spec) {
    const nodos = buscarTodos(spec.userMessage?.selector);
    return (nodos[nodos.length - 1]?.textContent ?? "").trim() || null;
}
function leerEtiquetaModelo(spec) {
    const el = spec.modelLabel ? buscar(spec.modelLabel.selector) : null;
    const t = el ? textoConEspacios(el) : undefined;
    return t && t.length > 0 && t.length < 120 ? t : null;
}
function textoConEspacios(el) {
    let t = "";
    let padre = null;
    const w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    for (let n = w.nextNode(); n; n = w.nextNode()) {
        t += (padre && n.parentNode !== padre ? " " : "") + (n.textContent ?? "");
        padre = n.parentNode;
    }
    return t.replace(/\s+/g, " ").trim();
}
async function leer(spec, vence) {
    const nodo = ultimoNodoAsistente(spec);
    const canvas = await leerCanvas(spec, nodo);
    const archivos = await leerArchivos(spec, nodo, vence);
    const mensaje = nodo ? leerRespuesta(spec, nodo) : { texto: "", markdown: null };
    const markdowns = [nodo && mensaje, canvas].filter(Boolean).map((p) => p.markdown);
    // Dónde termina el mensaje: la marca del final se busca ahí, aunque después venga el canvas.
    const finDelMensaje = canvas && [mensaje.texto.length, mensaje.markdown?.length ?? 0];
    const falla = spec.fallaDeCarga ? nodo?.querySelector(spec.fallaDeCarga) : null;
    return {
        error: falla ? `page-failure:${(falla.innerText ?? "").trim()}` : nodo ? null : "answer-not-found",
        text: canvas ? `${mensaje.texto}\n\n${canvas.texto}` : mensaje.texto,
        // Si falta el de una parte no va ninguno: a medias parecería entero.
        markdown: markdowns.length === 0 || markdowns.includes(null) ? null : markdowns.filter(Boolean).join("\n\n"),
        finDelMensaje,
        archivos: archivos ? { leidos: archivos.leidos, total: archivos.total, partes: archivos.partes } : null,
        userText: leerMensajeUsuario(spec, nodo),
        ultimoUserText: leerUltimoMensajeUsuario(spec),
        fuentesHref: contarEnlacesDeFuente(nodo),
        html: nodo ? nodo.outerHTML + (canvas ? "\n" + canvas.html : "") + (archivos ? "\n" + archivos.html : "") : null,
        informeEnIframe: !!(spec.informeEnIframe && nodo?.closest(spec.informeEnIframe.turno)?.querySelector(spec.informeEnIframe.iframe)),
        generating: estaGenerando(spec),
        completionKind: spec.completion.kind,
        quiescenceMs: spec.completion.quiescenceMs,
        modelLabel: leerEtiquetaModelo(spec),
    };
}
const seguimiento = { largo: -1, desde: 0 };
// `cola`: cuántos de los últimos caracteres de la respuesta quiere el motor, que busca ahí la marca del final.
function estadoDeGeneracion(spec, cola) {
    const nodo = ultimoNodoAsistente(spec);
    const texto = textoDelAsistente(spec, nodo);
    const largo = texto.length;
    const actividad = largo + (nodo?.textContent?.length ?? 0);
    const ahora = Date.now();
    if (actividad !== seguimiento.largo) {
        seguimiento.largo = actividad;
        seguimiento.desde = ahora;
    }
    const quietoMs = ahora - seguimiento.desde;
    const generando = estaGenerando(spec) ?? (actividad > 0 && quietoMs < spec.completion.quiescenceMs ? true : null);
    // Con texto en el compositor el prompt no se envió; la respuesta quieta es una de antes.
    const fin = largo === 0 || generando === true || compositorConTexto(spec) ? null
        : spec.completion.kind === "element-gone" ? "observado"
            : quietoMs >= spec.completion.quiescenceMs ? "deducido"
                : null;
    desbloquearScroll(spec);
    return { generando, largo, quietoMs, fin, cola: cola ? texto.trimEnd().slice(-cola) : "", zoom: outerWidth > 0 && innerWidth > 0 ? Math.round((outerWidth / innerWidth) * 100) : null, ...cuentas(spec) };
}
function compositorConTexto(spec) {
    const el = buscar(spec.composer.selector);
    return !!el && /\S/.test(el.value ?? el.textContent ?? "");
}
function desbloquearScroll(spec) {
    for (let e = buscar(spec.composer.selector)?.parentElement; e && e !== document.documentElement; e = e.parentElement) {
        const s = getComputedStyle(e);
        const y = s.overflowY === "hidden" && e.scrollHeight > e.clientHeight + 1;
        const x = s.overflowX === "hidden" && e.scrollWidth > e.clientWidth + 1;
        if (y)
            e.style.overflowY = "auto";
        if (x)
            e.style.overflowX = "auto";
        if (x || y)
            return;
    }
}
const ATRIBUTOS_ESTRUCTURALES = ["id", "class", "data-testid", "data-test-id", "aria-label", "role", "name", "type"];
function recortar(texto, max = 80) {
    const t = texto.replace(/\s+/g, " ").trim();
    return t.length > max ? `${t.slice(0, max)}…` : t;
}
function describir(el) {
    const atributos = {};
    for (const a of ATRIBUTOS_ESTRUCTURALES) {
        const v = el.getAttribute(a);
        if (v !== null)
            atributos[a] = recortar(v, 120);
    }
    return { etiqueta: el.tagName.toLowerCase(), atributos };
}
function contar(selector) {
    if (!selector)
        return null;
    try {
        return document.querySelectorAll(selector).length;
    }
    catch {
        return "invalido";
    }
}
// Por qué no está el compositor; null si está. Sin una señal de sesión cerrada en la descripción no se sabe más.
function sinCompositor(spec) {
    if (buscar(spec.composer.selector))
        return null;
    if (!spec.sinSesion)
        return "composer-missing";
    return buscar(spec.sinSesion.selector) ? "signed-out" : "page-changed";
}
function diagnostico(spec) {
    const selectores = {
        "composer.selector": contar(spec.composer.selector),
        "sinSesion.selector": contar(spec.sinSesion?.selector),
        "assistantMessage.selector": contar(spec.assistantMessage.selector),
        "userMessage.selector": contar(spec.userMessage?.selector),
        "modelLabel.selector": contar(spec.modelLabel?.selector),
        "bloquesSvg.selector": contar(spec.bloquesSvg?.selector),
        "completion.selector": contar(spec.completion.kind === "element-gone" ? spec.completion.selector : undefined),
    };
    (spec.assistantMessage.exclude ?? []).forEach((s, i) => (selectores[`assistantMessage.exclude[${i}]`] = contar(s)));
    for (const [grupo, valores] of Object.entries({ canvas: spec.canvas, archivos: spec.archivos, informeEnIframe: spec.informeEnIframe })) {
        for (const [campo, s] of Object.entries(valores ?? {}))
            if (campo !== "frameUrl")
                selectores[`${grupo}.${campo}`] = contar(s);
    }
    const cuadrosDeTexto = buscarTodos('textarea, [contenteditable="true"], [contenteditable=""], input[type="text"], input:not([type])').slice(0, 20).map(describir);
    const textoLargo = buscarTodos("main *, body > div *")
        .filter((el) => (el.textContent ?? "").length > 500 && Array.from(el.children).every((h) => (h.textContent ?? "").length < 500))
        .slice(0, 10)
        .map((el) => ({ ...describir(el), largo: (el.textContent ?? "").length, inicio: recortar(el.textContent ?? "") }));
    const compositor = buscar(spec.composer.selector);
    let zona = compositor;
    for (let nivel = 0; zona && nivel < 4; nivel++)
        zona = zona.parentElement;
    const controles = zona ? Array.from(zona.querySelectorAll("button, [role=button], input[type=file]")).slice(0, 30).map((el) => ({
        ...describir(el),
        deshabilitado: el.disabled === true || el.getAttribute("aria-disabled") === "true",
    })) : [];
    const iframes = buscarTodos("iframe").slice(0, 20).map((f) => {
        let origen = "";
        try {
            const u = new URL(f.src, location.href);
            origen = u.origin + u.pathname;
        }
        catch {
            origen = "unreadable-src";
        }
        return { ...describir(f), origen, titulo: recortar(f.getAttribute("title") ?? "") };
    });
    const shadowRoots = buscarTodos("*").filter((el) => el.shadowRoot !== null).slice(0, 20).map(describir);
    return { url: location.origin + location.pathname, sinCompositor: sinCompositor(spec), selectores, cuadrosDeTexto, textoLargo, controlesCercaDelCompositor: controles, iframes, shadowRoots };
}
function inputArchivo(spec) {
    document.querySelectorAll("[data-chatcog-file]").forEach((el) => el.removeAttribute("data-chatcog-file"));
    let zona = buscar(spec.composer.selector);
    let input = null;
    const aceptaTexto = (i) => !i.accept || /text|\.txt|\*\/\*/.test(i.accept);
    for (let nivel = 0; zona && !input && nivel <= 6; nivel++) {
        input = Array.from(zona.querySelectorAll('input[type="file"]')).find(aceptaTexto) ?? null;
        zona = zona.parentElement;
    }
    const todos = buscarTodos('input[type="file"]');
    input = input ?? todos.find(aceptaTexto) ?? null;
    if (!input)
        return { encontrado: false, cantidad: 0 };
    input.setAttribute("data-chatcog-file", "1");
    return { encontrado: true, cantidad: todos.length, selector: '[data-chatcog-file="1"]', accept: input.accept, multiple: input.multiple, ...describir(input) };
}
    const pedidos = new Map();
    const correr = (p) => {
        switch (p.op) {
            case "escribir":
                return escribir(p.spec, p.texto ?? "", p.vence);
            case "leer":
                return leer(p.spec, p.vence);
            case "leerCompositor":
                return Promise.resolve(leerCompositor(p.spec));
            case "chatVacio":
                return Promise.resolve(chatVacio(p.spec));
            case "estado":
                return Promise.resolve(estadoDeGeneracion(p.spec, p.cola));
            case "diagnostico":
                return Promise.resolve(diagnostico(p.spec));
            case "inputArchivo":
                return Promise.resolve(inputArchivo(p.spec));
            default:
                return Promise.reject(new Error(`unknown-operation:${String(p.op)}`));
        }
    };
    window.__chatcog = {
        version: 1,
        // Lo que usan enviar.js, leer-todos.js y binarios.js.
        funciones: { siSigue, buscar, buscarTodos, dormir, leerCompositor, cuentas, leer, leerMensajeUsuario, leerRespuesta, codigoSvg },
        pedir(json) {
            let p;
            try {
                p = JSON.parse(json);
            }
            catch (e) {
                return `error:not-json:${e instanceof Error ? e.message : String(e)}`;
            }
            // Lo que llega cuando el motor ya se rindió no se hace.
            if (p.vence && Date.now() >= p.vence)
                return "error:expired:";
            pedidos.set(p.id, { estado: "pendiente" });
            correr(p).then((resultado) => pedidos.set(p.id, { estado: "listo", resultado }), (e) => pedidos.set(p.id, { estado: "error", error: e instanceof Error ? e.message : String(e) }));
            return "ok";
        },
        consultar(id) {
            const e = pedidos.get(id);
            if (!e)
                return JSON.stringify({ estado: "error", error: `unknown-request:${id}` });
            if (e.estado !== "pendiente")
                pedidos.delete(id);
            return JSON.stringify(e);
        },
    };
})();
