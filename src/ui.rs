use chrono::Utc;
use topcoat::{
    Result,
    context::Cx,
    router::{
        Slot,
        layout,
        request::uri,
    },
    view::{View, class, component, layout, view},
};
use uuid::Uuid;

use crate::{
    auth::{current_path, current_user, require_user},
    labels::NavLabel,
    notes::{self, NoteCard, PageKind, SidebarData},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Notes,
    Archive,
    Trash,
    Tag,
    Plus,
    Search,
    Pin,
    Restore,
    Close,
    Logout,
    Link,
    Image,
    Pencil,
    Keep,
}

#[component]
pub async fn icon(cx: &Cx, name: Icon) -> Result<impl View> {
    Ok(view! {
        <svg
            class="icon"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.7"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            if name == Icon::Notes {
                <path d="M6 3.75h9.5L19 7.25v13H6z"></path>
                <path d="M9 9h6M9 12.5h6M9 16h3.5"></path>
            } else if name == Icon::Archive {
                <path d="M4 8h16v12H4z"></path>
                <path d="M3 4h18v4H3zM9.5 12h5"></path>
            } else if name == Icon::Trash {
                <path d="M4 6.5h16M9 6.5V4h6v2.5M7 6.5l1 13h8l1-13"></path>
                <path d="M10 10v6M14 10v6"></path>
            } else if name == Icon::Tag {
                <path d="M20.4 13.4 13.4 20.4 3.6 10.6V3.6h7l9.8 9.8z"></path>
                <circle cx="8.2" cy="8.2" r="1.2"></circle>
            } else if name == Icon::Plus {
                <path d="M12 5v14M5 12h14"></path>
            } else if name == Icon::Search {
                <circle cx="10.5" cy="10.5" r="6.5"></circle>
                <path d="m16 16 4.5 4.5"></path>
            } else if name == Icon::Pin {
                <path d="m9 3 6.2 6.2-2.4 2.4 3.6 3.6-1.4 1.4-3.6-3.6-2.4 2.4L3 9z"></path>
                <path d="m11.6 15.4-3.2 3.2"></path>
            } else if name == Icon::Restore {
                <path d="M3.5 4v5.5H9"></path>
                <path d="M4.5 15a8 8 0 1 0 .8-7.1L3.5 9.5"></path>
            } else if name == Icon::Close {
                <path d="M6 6l12 12M18 6 6 18"></path>
            } else if name == Icon::Logout {
                <path d="M10 5H5v14h5M14 8l4 4-4 4M8 12h10"></path>
            } else if name == Icon::Link {
                <path d="M10 13.5a4 4 0 0 0 5.7 0l2.8-2.8a4 4 0 0 0-5.7-5.7L11.5 6.3"></path>
                <path d="M14 10.5a4 4 0 0 0-5.7 0l-2.8 2.8a4 4 0 0 0 5.7 5.7l1.3-1.3"></path>
            } else if name == Icon::Image {
                <rect x="3.5" y="4.5" width="17" height="15" rx="1.5"></rect>
                <circle cx="9" cy="10" r="1.7"></circle>
                <path d="m4 17 5.2-4.7 3.2 2.8 3.5-3.3L20 16"></path>
            } else if name == Icon::Pencil {
                <path d="M4 20h4L19.5 8.5a2.1 2.1 0 0 0-3-3L5 17v3z"></path>
                <path d="m14.5 6.5 3 3"></path>
            } else if name == Icon::Keep {
                <path d="M4 5.5h16M4 12h16M4 18.5h10"></path>
                <path d="M19 16.5v5M16.5 19h5"></path>
            }
        </svg>
    })
}

#[component]
async fn brand(cx: &Cx, href: &str) -> Result<impl View> {
    Ok(view! {
        <a class="brand" href=(href) aria-label="keep home">
            <span class="brand-mark" aria-hidden="true">"p_"</span>
            <span class="brand-word">"keep"</span>
        </a>
    })
}

#[layout("/")]
pub async fn root_layout(cx: &Cx, slot: Slot<'_>) -> Result<impl View> {
    let path = uri(cx).path().to_string();
    let auth_path = matches!(
        path.as_str(),
        "/login" | "/signup" | "/forgot-password" | "/reset-password"
    );
    let secure = crate::state::config(cx).secure_cookies;
    if auth_path {
        return Ok(view! {
            <!DOCTYPE html>
            <html lang="en">
                <head>
                    <meta charset="utf-8">
                    <meta name="viewport" content="width=device-width, initial-scale=1">
                    <meta name="color-scheme" content="light dark">
                    <meta name="theme-color" content="#f4f1e9">
                    <meta name="description" content="keep — a quiet, private place for your notes.">
                    <title>"keep — private notes"</title>
                    <link rel="icon" type="image/svg+xml" href="/favicon.svg">
                    <link rel="stylesheet" href="/app.css">
                </head>
                <body class="auth-body">
                    <a class="skip-link" href="#main">"skip to content"</a>
                    <main class="auth-shell" id="main">
                        <aside class="auth-brand-panel" aria-label="about keep">
                            brand(href: "/login")
                            <div class="auth-brand-copy">
                                <p class="eyebrow">"personal workspace"</p>
                                <p class="auth-display">"notes,"<br>"kept."</p>
                                <p class="auth-manifesto">"a quiet place for the things you want to remember. no feed, no noise, no audience."</p>
                            </div>
                            <div class="auth-brand-foot">
                                <span>"private by default"</span>
                                <span>"AGPL-3.0"</span>
                            </div>
                        </aside>
                        <section class="auth-pane">
                            <div class="auth-mobile-brand">
                                brand(href: "/login")
                                <span class="mono-label">"private notes"</span>
                            </div>
                            <div class="auth-pane-inner">
                                (slot)
                            </div>
                            <footer class="auth-footer">
                                <span>"© 2026 prefill"</span>
                                <a href="https://github.com/sahil0x01/prefill-keep">"source"</a>
                                <span>"AGPL-3.0"</span>
                            </footer>
                        </section>
                    </main>
                </body>
            </html>
        });
    }

    let user = require_user(cx).await?;
    let sidebar = notes::sidebar_data(cx).await?;
    let next = current_path(cx);
    let active_label = notes::current_label_from_path(cx, sidebar);
    let hsts = secure;
    let _ = hsts;
    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                <meta name="color-scheme" content="light dark">
                <meta name="theme-color" content="#f4f1e9">
                <meta name="description" content="keep — a quiet, private place for your notes.">
                <title>"keep — notes"</title>
                <link rel="icon" type="image/svg+xml" href="/favicon.svg">
                <link rel="stylesheet" href="/app.css">
                <script src="/editor.js" defer=""></script>
            </head>
            <body class="app-body">
                <a class="skip-link" href="#main">"skip to content"</a>
                <div class="app-shell">
                    <aside class="sidebar" aria-label="workspace">
                        <div class="sidebar-head">
                            brand(href: "/")
                            <button
                                class="icon-button sidebar-labels-button"
                                type="button"
                                data-open-labels=""
                                title="manage labels"
                                aria-label="manage labels"
                            >
                                icon(name: Icon::Pencil)
                            </button>
                        </div>
                        <nav class="sidebar-nav" aria-label="notes">
                            <a
                                href="/"
                                class=(class!("nav-item" if path == "/", "is-active" if path == "/"))
                                aria-current=(if path == "/" { "page" } else { "false" })
                            >
                                icon(name: Icon::Notes)
                                <span class="nav-text">"notes"</span>
                                <span class="nav-count">(sidebar.counts.active)</span>
                            </a>
                            <a
                                href="/archive"
                                class=(class!("nav-item" if path == "/archive", "is-active" if path == "/archive"))
                                aria-current=(if path == "/archive" { "page" } else { "false" })
                            >
                                icon(name: Icon::Archive)
                                <span class="nav-text">"archive"</span>
                                <span class="nav-count">(sidebar.counts.archived)</span>
                            </a>
                            <a
                                href="/trash"
                                class=(class!("nav-item" if path == "/trash", "is-active" if path == "/trash"))
                                aria-current=(if path == "/trash" { "page" } else { "false" })
                            >
                                icon(name: Icon::Trash)
                                <span class="nav-text">"trash"</span>
                                <span class="nav-count">(sidebar.counts.trashed)</span>
                            </a>
                        </nav>
                        <div class="sidebar-section">
                            <div class="sidebar-section-head">
                                <span class="mono-label">"labels"</span>
                                <button class="text-button" type="button" data-open-labels="">"edit"</button>
                            </div>
                            if sidebar.labels.is_empty() {
                                <button class="label-empty" type="button" data-open-labels="">"no labels yet. make one."</button>
                            } else {
                                <div class="label-list">
                                    for label in &sidebar.labels {
                                        let label_path = format!("/labels/{}", label.id);
                                        let label_active = path == label_path;
                                        <a
                                            href=(label_path)
                                            class=(class!("label-link" if label_active, "is-active" if label_active))
                                            aria-current=(if label_active { "page" } else { "false" })
                                        >
                                            <span class="label-hash" aria-hidden="true">"#"</span>
                                            <span class="label-name">(label.name)</span>
                                            <span class="label-count">(label.note_count)</span>
                                        </a>
                                    }
                                </div>
                            }
                        </div>
                        <div class="sidebar-foot">
                            <form class="account-form" method="post" action="/logout">
                                <div class="account-copy">
                                    <span class="mono-label">"signed in as"</span>
                                    <span class="account-email" title=(user.email.as_str())>(user.email)</span>
                                </div>
                                <button class="icon-button" type="submit" title="sign out" aria-label="sign out">
                                    icon(name: Icon::Logout)
                                </button>
                            </form>
                            <p class="sidebar-credit">
                                <span>"v" (env!("CARGO_PKG_VERSION"))</span>
                                <span aria-hidden="true">"·"</span>
                                <a href="https://github.com/sahil0x01/prefill-keep">"AGPL-3.0"</a>
                            </p>
                        </div>
                    </aside>
                    <main class="main" id="main">
                        <noscript>
                            <p class="noscript-note">"the note editor needs javascript. search, labels, and your notes still work without it."</p>
                        </noscript>
                        (slot)
                    </main>
                </div>

                <dialog
                    class="dialog composer-dialog"
                    id="note-editor"
                    aria-labelledby="note-dialog-title"
                    data-current-label=(active_label.map(|id| id.to_string()))
                >
                    <form class="composer" id="note-form" method="post" action="/notes" data-editor-form="">
                        <input type="hidden" name="content_json" id="note-content-json" value="">
                        <input type="hidden" name="next" value=(next)>
                        <header class="dialog-head">
                            <div>
                                <p class="eyebrow" id="note-dialog-title">"new note"</p>
                                <p class="dialog-subtitle" id="note-dialog-subtitle">"make a small record of something."</p>
                            </div>
                            <button class="icon-button" type="button" data-close-dialog="" aria-label="close editor">
                                icon(name: Icon::Close)
                            </button>
                        </header>
                        <input
                            class="composer-title"
                            id="note-title"
                            name="title"
                            type="text"
                            maxlength="200"
                            placeholder="title"
                            aria-label="note title"
                            autocomplete="off"
                            data-editor-title=""
                        >
                        <div class="editor-shell">
                            <div class="editor-toolbar" role="toolbar" aria-label="text formatting">
                                <button class="tool tool-text" type="button" data-editor-command="bold" aria-label="bold" title="bold"><span aria-hidden="true">"B"</span></button>
                                <button class="tool tool-text tool-italic" type="button" data-editor-command="italic" aria-label="italic" title="italic"><span aria-hidden="true">"I"</span></button>
                                <button class="tool tool-text tool-underline" type="button" data-editor-command="underline" aria-label="underline" title="underline"><span aria-hidden="true">"U"</span></button>
                                <button class="tool tool-text" type="button" data-editor-command="heading" aria-label="heading" title="heading"><span aria-hidden="true">"H2"</span></button>
                                <button class="tool tool-text" type="button" data-editor-command="bulletList" aria-label="bullet list" title="bullet list"><span aria-hidden="true">"• list"</span></button>
                                <button class="tool tool-text" type="button" data-editor-command="orderedList" aria-label="numbered list" title="numbered list"><span aria-hidden="true">"1. list"</span></button>
                                <button class="tool tool-text" type="button" data-editor-command="blockquote" aria-label="quote" title="quote"><span aria-hidden="true">"quote"</span></button>
                                <button class="tool" type="button" data-editor-command="link" aria-label="add link" title="add link">
                                    icon(name: Icon::Link)
                                </button>
                                <button class="tool" type="button" data-editor-command="image" aria-label="add image" title="add image">
                                    icon(name: Icon::Image)
                                </button>
                                <span class="toolbar-spacer"></span>
                                <button class="tool tool-wide" type="button" data-editor-command="clear" aria-label="clear formatting" title="clear formatting">"clear"</button>
                            </div>
                            <div class="editor-content" id="note-editor-content" data-editor-content=""></div>
                            <p class="editor-help" id="editor-help">"rich text · images up to 8 MB."</p>
                        </div>
                        <input
                            type="file"
                            id="editor-image-input"
                            class="visually-hidden"
                            accept="image/png,image/jpeg,image/webp,image/gif"
                            data-editor-image=""
                        >
                        <div class="composer-labels">
                            <span class="mono-label">"labels"</span>
                            if sidebar.labels.is_empty() {
                                <button class="text-button" type="button" data-open-labels="">"create one first"</button>
                            } else {
                                <div class="label-checks">
                                    for label in &sidebar.labels {
                                        <label class="check-chip">
                                            <input type="checkbox" name="labels" value=(label.id)>
                                            <span>
                                                <span class="label-hash" aria-hidden="true">"#"</span>
                                                (label.name)
                                            </span>
                                        </label>
                                    }
                                </div>
                            }
                        </div>
                        <footer class="composer-foot">
                            <fieldset class="color-field">
                                <legend class="visually-hidden">"note color"</legend>
                                <label class="swatch swatch--paper" title="paper">
                                    <input type="radio" name="color" value="paper" checked="">
                                    <span class="visually-hidden">"paper"</span>
                                </label>
                                <label class="swatch swatch--sand" title="sand">
                                    <input type="radio" name="color" value="sand">
                                    <span class="visually-hidden">"sand"</span>
                                </label>
                                <label class="swatch swatch--sage" title="sage">
                                    <input type="radio" name="color" value="sage">
                                    <span class="visually-hidden">"sage"</span>
                                </label>
                                <label class="swatch swatch--blush" title="blush">
                                    <input type="radio" name="color" value="blush">
                                    <span class="visually-hidden">"blush"</span>
                                </label>
                                <label class="swatch swatch--sky" title="sky">
                                    <input type="radio" name="color" value="sky">
                                    <span class="visually-hidden">"sky"</span>
                                </label>
                                <label class="swatch swatch--lilac" title="lilac">
                                    <input type="radio" name="color" value="lilac">
                                    <span class="visually-hidden">"lilac"</span>
                                </label>
                            </fieldset>
                            <div class="composer-actions">
                                <p class="form-error" id="note-form-error" role="alert" hidden=""></p>
                                <button class="button button-quiet" type="button" data-close-dialog="">"cancel"</button>
                                <button class="button button-primary" type="submit" id="note-save-button">"save note"</button>
                            </div>
                        </footer>
                    </form>
                </dialog>

                <dialog class="dialog labels-dialog" id="label-manager" aria-labelledby="label-dialog-title">
                    <div class="dialog-head">
                        <div>
                            <p class="eyebrow" id="label-dialog-title">"labels"</p>
                            <p class="dialog-subtitle">"small handles for the things you keep."</p>
                        </div>
                        <button class="icon-button" type="button" data-close-dialog="" aria-label="close labels">
                            icon(name: Icon::Close)
                        </button>
                    </div>
                    <form class="label-create" method="post" action="/labels" data-label-create="">
                        <input type="hidden" name="next" value=(next)>
                        <label class="visually-hidden" for="new-label-name">"new label name"</label>
                        <input id="new-label-name" name="name" type="text" maxlength="40" placeholder="new label" required="" autocomplete="off">
                        <button class="button button-primary" type="submit">"add"</button>
                    </form>
                    <p class="form-error" id="label-form-error" role="alert" hidden=""></p>
                    <div class="label-manager-list">
                        if sidebar.labels.is_empty() {
                            <p class="muted-copy">"no labels yet. add one above."</p>
                        } else {
                            for label in &sidebar.labels {
                                let delete_path = format!("/labels/{}/delete", label.id);
                                <div class="label-manager-row">
                                    <span class="label-manager-name">
                                        <span class="label-hash" aria-hidden="true">"#"</span>
                                        (label.name)
                                    </span>
                                    <span class="label-count">(label.note_count) " "</span>
                                    <form method="post" action=(delete_path) data-label-delete="" data-confirm="delete this label? your notes will stay.">
                                        <input type="hidden" name="next" value=(next)>
                                        <button class="icon-button icon-button-small" type="submit" aria-label=(format!("delete label {}", label.name)) title="delete label">
                                            icon(name: Icon::Trash)
                                        </button>
                                    </form>
                                </div>
                            }
                        }
                    </div>
                </dialog>
                <div class="toast" id="app-toast" role="status" aria-live="polite" hidden=""></div>
            </body>
        </html>
    })
}

#[component]
pub async fn page_header(
    cx: &Cx,
    eyebrow: &str,
    heading: &str,
    count: usize,
    search_action: &str,
    q: &str,
    show_capture: bool,
) -> Result<impl View> {
    let note_word = if count == 1 { "note" } else { "notes" };
    Ok(view! {
        <div class="page-topline">
            <span class="workspace-line"><span class="workspace-mark" aria-hidden="true">"p_"</span>" / keep"</span>
            <div class="top-actions">
                <button class="button button-quiet button-small" type="button" data-open-labels="">
                    icon(name: Icon::Tag)
                    <span>"labels"</span>
                </button>
                if show_capture {
                    <button class="button button-primary button-small" type="button" data-open-note="">
                        icon(name: Icon::Plus)
                        <span>"new note"</span>
                    </button>
                }
            </div>
        </div>
        <header class="page-heading">
            <div class="page-heading-copy">
                <p class="eyebrow">(eyebrow)</p>
                <h1>(heading)</h1>
                <p class="page-meta">
                    if q.is_empty() {
                        (count) " " (note_word)
                    } else {
                        (count) " " (note_word) " matching “" (q) "”"
                    }
                </p>
            </div>
            <form class="search" role="search" method="get" action=(search_action)>
                <label class="visually-hidden" for="note-search">"search notes"</label>
                <span class="search-icon" aria-hidden="true">icon(name: Icon::Search)</span>
                <input
                    id="note-search"
                    class="search-input"
                    type="search"
                    name="q"
                    value=(q)
                    placeholder="search notes"
                    maxlength="200"
                    autocomplete="off"
                    spellcheck="false"
                >
                if !q.is_empty() {
                    <a class="search-clear" href=(search_action) aria-label="clear search" title="clear search">
                        icon(name: Icon::Close)
                    </a>
                }
            </form>
        </header>
        if show_capture {
            <button class="quick-capture" type="button" data-open-note="">
                <span class="quick-plus" aria-hidden="true">"+"</span>
                <span>"take a note..."</span>
                <span class="quick-hint">"write it down before it goes"</span>
            </button>
        }
    })
}

#[component]
pub async fn notes_grid(cx: &Cx, notes: &[NoteCard], kind: PageKind, next: &str, q: &str) -> Result<impl View> {
    if notes.is_empty() {
        return empty_state(cx, kind: kind, q: q, next: next).await;
    }
    Ok(view! {
        <section class="notes-grid" aria-label="notes">
            for note in notes {
                #[key(note.id)]
                note_card(note: note, kind: kind, next: next)
            }
        </section>
    })
}

#[component]
async fn empty_state(cx: &Cx, kind: PageKind, q: &str, next: &str) -> Result<impl View> {
    let _ = next;
    let (eyebrow, title, copy) = if !q.is_empty() {
        (
            "nothing found",
            "no notes match that search.",
            "try fewer words, or clear the search to see everything.",
        )
    } else {
        match kind {
            PageKind::Notes => (
                "a blank page",
                "nothing here yet.",
                "take a note. it stays in this workspace, for your eyes only.",
            ),
            PageKind::Archive => (
                "quiet shelf",
                "nothing archived.",
                "notes you archive will wait here, out of the way.",
            ),
            PageKind::Trash => (
                "all clear",
                "trash is empty.",
                "notes you delete will sit here until you remove them for good.",
            ),
            PageKind::Label => (
                "no matches",
                "no notes with this label yet.",
                "add this label to a note and it will show up here.",
            ),
        }
    };
    Ok(view! {
        <section class="empty-state" aria-labelledby="empty-title">
            <p class="empty-mark" aria-hidden="true">"p_"</p>
            <p class="eyebrow">(eyebrow)</p>
            <h2 id="empty-title">(title)</h2>
            <p>(copy)</p>
            if !q.is_empty() {
                <a class="button button-quiet" href=(uri(cx).path())>"clear search"</a>
            } else if kind == PageKind::Notes || kind == PageKind::Label {
                <button class="button button-primary" type="button" data-open-note="">"take a note"</button>
            }
        </section>
    })
}

#[component]
async fn note_card(cx: &Cx, note: &NoteCard, kind: PageKind, next: &str) -> Result<impl View> {
    let editable = kind != PageKind::Trash;
    let color = NoteColorClass::from_str(&note.color);
    let title = if note.title.is_empty() {
        "untitled".to_string()
    } else {
        note.title.clone()
    };
    let display_title_class = if note.title.is_empty() {
        "note-title is-placeholder"
    } else {
        "note-title"
    };
    let preview = note.content_text.trim();
    let timestamp = note.updated_at.to_rfc3339();
    let human_time = notes::relative_time(note.updated_at);
    let pin_path = format!("/notes/{}/pin", note.id);
    let archive_path = format!("/notes/{}/archive", note.id);
    let trash_path = format!("/notes/{}/trash", note.id);
    let restore_path = format!("/notes/{}/restore", note.id);
    let delete_path = format!("/notes/{}/delete", note.id);
    Ok(view! {
        <article class=(class!("note", color.class_name()))>
            <header class="note-head">
                <h2 class="note-heading">
                    if editable {
                        <button class="note-open-link" type="button" data-note-open="" data-note-id=(note.id) aria-label=(format!("edit note: {}", title))>
                            <span class=(display_title_class)>(title)</span>
                        </button>
                    } else {
                        <span class=(display_title_class)>(title)</span>
                    }
                </h2>
                if kind == PageKind::Notes || kind == PageKind::Label {
                    <form method="post" action=(pin_path) class="inline-form">
                        <input type="hidden" name="next" value=(next)>
                        <button
                            class=(class!("pin-button" if note.pinned, "is-pinned" if note.pinned))
                            type="submit"
                            title=(if note.pinned { "unpin note" } else { "pin note" })
                            aria-label=(if note.pinned { "unpin note" } else { "pin note" })
                            aria-pressed=(note.pinned)
                        >
                            icon(name: Icon::Pin)
                        </button>
                    </form>
                }
            </header>
            if let Some(cover) = &note.cover_image_url {
                if editable {
                    <button class="note-image-button" type="button" data-note-open="" data-note-id=(note.id) aria-label=(format!("edit note: {}", title))>
                        <img class="note-image" src=(cover) alt=(format!("image in {}", title)) loading="lazy">
                    </button>
                } else {
                    <img class="note-image" src=(cover) alt=(format!("image in {}", title)) loading="lazy">
                }
            }
            if !preview.is_empty() {
                if editable {
                    <button class="note-preview" type="button" data-note-open="" data-note-id=(note.id) aria-label=(format!("edit note: {}", title))>
                        <span class="note-preview-text">(preview)</span>
                    </button>
                } else {
                    <p class="note-preview-text">(preview)</p>
                }
            }
            if !note.labels.0.is_empty() {
                <div class="note-labels" aria-label="labels">
                    for label in &note.labels.0 {
                        <a class="note-label" href=(format!("/labels/{}", label.id))>
                            <span aria-hidden="true">"#"</span>(label.name)
                        </a>
                    }
                </div>
            }
            <footer class="note-foot">
                <time class="note-time" datetime=(timestamp) title=(timestamp)>(human_time)</time>
                <div class="note-actions">
                    match kind {
                        PageKind::Notes | PageKind::Label => {
                            <form method="post" action=(archive_path) class="inline-form">
                                <input type="hidden" name="next" value=(next)>
                                <button class="icon-button icon-button-small" type="submit" title="archive note" aria-label="archive note">
                                    icon(name: Icon::Archive)
                                </button>
                            </form>
                            <form method="post" action=(trash_path) class="inline-form">
                                <input type="hidden" name="next" value=(next)>
                                <button class="icon-button icon-button-small" type="submit" title="move note to trash" aria-label="move note to trash">
                                    icon(name: Icon::Trash)
                                </button>
                            </form>
                        }
                        PageKind::Archive => {
                            <form method="post" action=(archive_path) class="inline-form">
                                <input type="hidden" name="next" value=(next)>
                                <button class="icon-button icon-button-small" type="submit" title="unarchive note" aria-label="unarchive note">
                                    icon(name: Icon::Restore)
                                </button>
                            </form>
                            <form method="post" action=(trash_path) class="inline-form">
                                <input type="hidden" name="next" value=(next)>
                                <button class="icon-button icon-button-small" type="submit" title="move note to trash" aria-label="move note to trash">
                                    icon(name: Icon::Trash)
                                </button>
                            </form>
                        }
                        PageKind::Trash => {
                            <form method="post" action=(restore_path) class="inline-form">
                                <input type="hidden" name="next" value=(next)>
                                <button class="icon-button icon-button-small" type="submit" title="restore note" aria-label="restore note">
                                    icon(name: Icon::Restore)
                                </button>
                            </form>
                            <form method="post" action=(delete_path) class="inline-form" data-confirm="delete this note forever? this cannot be undone.">
                                <input type="hidden" name="next" value=(next)>
                                <button class="icon-button icon-button-small danger" type="submit" title="delete note forever" aria-label="delete note forever">
                                    icon(name: Icon::Trash)
                                </button>
                            </form>
                        }
                    }
                </div>
            </footer>
        </article>
    })
}

struct NoteColorClass(&'static str);

impl NoteColorClass {
    fn from_str(value: &str) -> Self {
        match value {
            "sand" => Self("note--sand"),
            "sage" => Self("note--sage"),
            "blush" => Self("note--blush"),
            "sky" => Self("note--sky"),
            "lilac" => Self("note--lilac"),
            _ => Self("note--paper"),
        }
    }

    fn class_name(&self) -> &'static str {
        self.0
    }
}

pub fn current_year() -> i32 {
    use chrono::Datelike;
    Utc::now().year()
}

pub fn labels_json(labels: &[NavLabel]) -> String {
    serde_json::to_string(
        &labels
            .iter()
            .map(|label| serde_json::json!({"id": label.id, "name": label.name, "count": label.note_count}))
            .collect::<Vec<_>>(),
    )
    .unwrap_or_else(|_| "[]".to_string())
}

pub fn label_checkboxes(labels: &[NavLabel], selected: Uuid) -> Vec<(Uuid, String, bool)> {
    labels
        .iter()
        .map(|label| (label.id, label.name.clone(), label.id == selected))
        .collect()
}

pub fn active_count(sidebar: &SidebarData) -> i64 {
    sidebar.counts.active
}
