<img src="brand/icon.svg" width="96" alt="ChatCOG icon: an open gear with one line coming out of it">

# ChatCOG

ChatCOG (Coordinated Output Gateway) is a Rust-based engine that coordinates multiple AI web chats and merges their outputs into one, so other apps can be built on top of it.

It works on the providers' own web pages, with the accounts of the person using your app. It needs no API keys, and it never reads passwords, cookies or tokens.

## What it does

- Opens several AI chats inside your window, each one in its own panel, with sessions that stay signed in.
- Pastes a text in each chat, a different one for each if you want, and checks that it arrived whole.
- Sends only after a person said yes. There is no function that sends in one step.
- Tells you when each chat seems to have answered, reads the answers as text and as Markdown, and saves the images and files that come with them.
- Joins the answers into one text, in the order you give. That function is proved with [Verus](https://github.com/verus-lang/verus), not only tested.
- Keeps going in the same chats, for as many turns as you need, and freezes the pages you already read.

It does not depend on any UI toolkit. You give it a window and call `tick` once per frame, so it also works inside a library loaded by a game engine.

## Status

Early: the API can change between 0.x versions, so pin a tag. Panels work on Windows, with WebView2. Android is next. The parts that do not touch a page build everywhere.

It comes with page descriptions for ChatGPT, Claude, Consensus, DeepSeek, Gemini, GLM, Grok, Kimi, Mistral, Muse, Perplexity and Qwen. Providers change their pages without notice, so a description can stop working until it is updated.

## Use it

```toml
[dependencies]
chatcog = { git = "https://github.com/juanfernandezzz/ChatCOG", tag = "v0.1.2" }
```

A plain `cargo build` is enough; you do not need Verus. This asks two chats the same question and joins their answers:

```rust,no_run
use chatcog::raw_window_handle::HasWindowHandle;
use chatcog::{
    Browser, BrowserOptions, Chat, Error, Gateway, POLL_EVERY, Tasks, Text, join, sleep, specs,
};
use std::time::Duration;

/// Call it once, and then `tasks.tick()` once per frame, on the thread that owns the window.
fn ask(window: &impl HasWindowHandle, tasks: &Tasks) -> Result<(), Error> {
    let browser = Browser::new(BrowserOptions {
        data: "my-app-data/browser".into(),
        popup_title: "My app".into(),
        app_keys: Vec::new(),
        test_pages: None,
    });
    let web = Gateway::new(specs::SPECS);
    let left = web.open(&browser, window, "main", "claude", (0.0, 0.0, 600.0, 800.0))?;
    let right = web.open(
        &browser,
        window,
        "main",
        "gemini",
        (600.0, 0.0, 600.0, 800.0),
    )?;
    tasks.spawn(async move {
        if left.await.is_err() || right.await.is_err() {
            return;
        }
        let ids = ["claude".to_string(), "gemini".to_string()];
        let question = Text::from("How does a gear pump work?");
        let texts = ids.clone().map(|id| (id, question.clone()));
        web.paste(&texts, Duration::from_secs(30)).await;

        let pending = web.prepare_send(&ids, Chat::New).await;
        if !person_says_yes(pending.destinations()).await {
            return; // Dropping it sends nothing.
        }
        pending.confirmed_by_person().await;

        while !ids.iter().all(|id| web.answered(id)) {
            if sleep(POLL_EVERY).await.is_err() {
                return;
            }
            web.poll().await;
        }
        let answers = web.read(&ids).await;
        let labelled: Vec<_> = answers
            .iter()
            .map(|(id, a)| (id.as_str(), &a.text))
            .collect();
        println!("{}", join(&labelled).to_string_lossy());
    });
    Ok(())
}

/// Your own dialog: show where it would be sent and wait for the answer.
async fn person_says_yes(destinations: &[String]) -> bool {
    println!("Send to {}?", destinations.join(" and "));
    false
}
```

To load it from another language, build your app's side as a `cdylib`: [`crates/chatcog/examples/library.rs`](crates/chatcog/examples/library.rs) is a complete one, with `start`, `tick`, `yes` and `stop`. Call `shutdown` before unloading the library.

## Know when an answer is over

No page says it for certain. `Gateway::answered` and `PageState::finished` follow the page's own signs, which can be wrong: a page may look finished in the middle of an answer. Let the person decide when it is the end.

A mark helps. Your app asks for it in its prompt and tells the engine which one it is. The engine adds nothing to your text: it looks for the mark at the end of the answer to the last paste in each `poll`, ignores the spaces and the formatting around it, and takes it off the end of `text` and `markdown`. An answer without the mark is read the same. When a page shows a canvas or a report after the message, the mark of the message is no longer at the end, and it stays in the text.

```rust,no_run
use chatcog::{Gateway, Text};

const MARK: &str = "[[END]]";

/// Paste the text it gives instead of the question.
fn with_mark(web: &Gateway, id: &str, question: &str) -> Text {
    web.expect_mark(id, &MARK.into());
    format!("{question}\n\nWhen you finish, write {MARK} on the last line.").as_str().into()
}

/// After each `poll`: what your app can show next to the chat.
fn hint(web: &Gateway, id: &str) -> &'static str {
    match (web.looks_finished(id), web.answered(id)) {
        (true, _) => "finished, by its mark",
        (false, true) => "it may be finished",
        (false, false) => "writing",
    }
}
```

## Text or Markdown

`Reading` brings the same answer in two forms. `text` is plain. `markdown` keeps what the format says, so that a number is not taken for another one and a link keeps its address. Only `http`, `https` and `mailto` links are kept as links. Files stay apart, in `files`.

| In the answer | `text` | `markdown` |
| --- | --- | --- |
| A heading | `Dose` | `## Dose` |
| 10<sup>-3</sup> | `10-3` | `10<sup>-3</sup>` |
| **H<sub>2</sub>O** | `H2O` | `**H<sub>2</sub>O**` |
| [the guide](https://example.org/a) | `the guide` | `[the guide](https://example.org/a)` |
| A numbered list | `Weigh` | `1. Weigh` |
| A row of a table | `1 \| 5 \|` | `\| 1 \| 5 \|`, under its header |
| Code | `mg = 5` | the same, between fences, with its language |
| A quote | `Ask first.` | `> Ask first.` |

```rust,no_run
use chatcog::{Gateway, Text};

async fn answer_to_save(web: &Gateway, id: &str) -> Option<Text> {
    let (_, answer) = web.read(&[id.to_string()]).await.pop()?;
    answer.markdown.filter(|_| answer.problem.is_none())
}
```

## When something is not right

The engine writes nothing for a person: it gives errors, and your app writes its own words. The causes that a page gives come in `Error::Page`, as a code:

| Code | Where | What it means |
| --- | --- | --- |
| `line-breaks-changed` | `Gateway::paste_notice`, after a good paste | All the words arrived, but the page changed some line breaks. It can still be sent. |
| `load-failed:N` | `Gateway::open`, `Gateway::new_chat`, `Panel::navigate`, `Panel::reload` | No page came. `N` is the [WebErrorStatus](https://learn.microsoft.com/en-us/dotnet/api/microsoft.web.webview2.core.corewebview2weberrorstatus) of WebView2. |
| `answer-not-found` | `Reading::problem` | The page has no answer where its description says. |
| `signed-out` | `Gateway::why_no_composer` | The page shows the sign of a closed session. |
| `page-changed` | `Gateway::why_no_composer` | It shows neither the composer nor that sign: the provider may have changed its page. |
| `composer-missing` | `Gateway::why_no_composer` | There is no composer, and the description has no sign to tell why. |
| `specs-invalid:<id>:<field>` | `specs::check`, `Gateway::update_specs` | The first field of a description that is not right. |

`PasteError::NoComposer` says that there is no composer, and `why_no_composer` says why. Ask it when the page has finished loading:

```rust,no_run
use chatcog::{Error, Gateway, PasteError, Text};
use std::time::Duration;

/// A code for your app to put into words; None if all is well.
async fn paste(web: &Gateway, id: &str, text: Text) -> Option<String> {
    let (_, pasted) = web.paste(&[(id.into(), text)], Duration::from_secs(30)).await.pop()?;
    let cause = match pasted {
        Ok(_) => web.paste_notice(id),
        Err(PasteError::NoComposer) => web.why_no_composer(id).await,
        Err(PasteError::Failed(e)) => Some(e),
        Err(_) => return Some("not-pasted".into()),
    };
    match cause? {
        Error::Page { message } => Some(message),
        other => Some(other.to_string()),
    }
}
```

## Update the descriptions

When a provider changes its page, new descriptions fix it without a new version of your app and without opening the pages again. Your app gets the file and makes sure of who wrote it: the engine downloads nothing. The engine checks it whole, and if something is not right it changes nothing. An operation in progress ends with the description it started with. Whether a selector still finds something, only the page can tell.

```rust,no_run
use chatcog::{Error, Gateway, specs};
use std::path::Path;

/// At the start: the file of your app's folder if it is right, or else the descriptions that come with the engine.
fn start(folder: &Path) -> Gateway {
    let own = specs::from_folder(folder);
    Gateway::new(own.as_deref().unwrap_or(specs::SPECS))
}

/// Later, with a file that your app downloaded and verified.
fn update(web: &Gateway, downloaded: &str) -> Result<(), Error> {
    web.update_specs(downloaded)
}
```

## Freeze the pages you already read

A dozen chats keep working after they answer. `Gateway::freeze` stops a page: it stays in memory and does not reload when it comes back, but it runs nothing and does not repaint. Your app says when, once it has the text and the files. The engine does not freeze a page that is writing or whose files are being saved, and it unfreezes it before doing anything in it: paste, read, send, bring it to the front, focus it, navigate, reload. `poll` skips it and keeps its last state.

If a person is going to look at the page, bring it to the front: frozen, it does not answer to them. `Gateway::set_freezing(false)` turns all this off and unfreezes every page.

```rust,no_run
use chatcog::{Error, Gateway, Reading};
use std::path::Path;

async fn capture(web: &Gateway, id: &str, folder: &Path) -> Result<Reading, Error> {
    let (_, answer) = web.read(&[id.to_string()]).await.remove(0);
    web.files(id, folder).await?;
    if !web.freeze(id).await? {
        println!("{id} is still writing: try again later");
    }
    Ok(answer)
}
```

## Rules it keeps

- A person's yes sends one time, to the destinations it showed. Your app must ask a real person: the engine cannot see who said yes.
- On a provider's page it exposes no scripts, clicks or keys, and it opens only `https:` addresses.
- Signing in, captchas and choosing a model are always up to the person.

Each provider has its own terms for its web page; read them before you build on it. ChatCOG is not affiliated with any provider.

## Work on it

```text
cargo test -p chatcog-verified
cargo test -p chatcog --lib --test tasks
cargo test -p chatcog --test pages   # on Linux, the page scripts in a headless Chrome
cargo test -p chatcog        # on Windows it opens windows with test pages, never a provider
```

CI also runs Verus on `crates/chatcog-verified`. The public API is in English; comments and private names inside the code are in Spanish.

## Made with ChatCOG

If your app uses it, you can say so with the icon and the words "made with ChatCOG" («hecho con ChatCOG» in Spanish), linked to this repository. The terms are in [`brand/README.md`](brand/README.md).

## License

[Apache-2.0](LICENSE). The name and the icon have their own terms, in `brand/`.
