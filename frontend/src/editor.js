import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import Image from "@tiptap/extension-image";
import Placeholder from "@tiptap/extension-placeholder";

const EMPTY_DOC = { type: "doc", content: [] };
const MAX_IMAGE_BYTES = 8 * 1024 * 1024;

const $ = (selector, root = document) => root.querySelector(selector);
const $$ = (selector, root = document) => Array.from(root.querySelectorAll(selector));

document.addEventListener("DOMContentLoaded", () => {
  const dialog = $("#note-editor");
  const form = $("#note-form");
  const contentElement = $("#note-editor-content");

  if (!dialog || !form || !contentElement) {
    return;
  }

  const titleInput = $("#note-title");
  const contentInput = $("#note-content-json");
  const formError = $("#note-form-error");
  const editorHelp = $("#editor-help");
  const imageInput = $("#editor-image-input");
  const saveButton = $("#note-save-button");
  const dialogTitle = $("#note-dialog-title");
  const dialogSubtitle = $("#note-dialog-subtitle");
  const toast = $("#app-toast");
  let toastTimer = null;
  let activeNoteId = null;

  const editor = new Editor({
    element: contentElement,
    injectCSS: false,
    extensions: [
      StarterKit.configure({
        heading: { levels: [2, 3] },
        link: {
          openOnClick: false,
          autolink: true,
          linkOnPaste: true,
          HTMLAttributes: {
            rel: "noopener noreferrer nofollow",
            target: "_blank",
          },
        },
      }),
      Image.configure({
        inline: false,
        allowBase64: false,
        HTMLAttributes: { loading: "lazy" },
      }),
      Placeholder.configure({
        placeholder: "start anywhere. a thought, a list, a link…",
      }),
    ],
    content: EMPTY_DOC,
    editorProps: {
      attributes: {
        class: "prose",
        "aria-label": "note body",
      },
    },
    onUpdate: () => {
      syncContent();
      updateToolbar();
    },
    onSelectionUpdate: () => updateToolbar(),
    onTransaction: () => updateToolbar(),
  });

  function syncContent() {
    contentInput.value = JSON.stringify(editor.getJSON());
  }

  function setFormError(message) {
    if (!formError) {
      return;
    }
    formError.textContent = message || "";
    formError.hidden = !message;
  }

  function showToast(message) {
    if (!toast) {
      return;
    }
    toast.textContent = message;
    toast.hidden = false;
    window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => {
      toast.hidden = true;
    }, 4200);
  }

  function setBusy(busy, label) {
    if (saveButton) {
      saveButton.disabled = busy;
      saveButton.textContent = busy ? "saving…" : "save note";
    }
    if (editorHelp) {
      editorHelp.textContent = label || "rich text · images up to 8 MB.";
    }
  }

  function currentColor() {
    const checked = form.querySelector('input[name="color"]:checked');
    return checked ? checked.value : "paper";
  }

  function setColor(color) {
    $$('input[name="color"]', form).forEach((input) => {
      input.checked = input.value === color;
    });
  }

  function setLabels(labelIds) {
    const wanted = new Set(labelIds || []);
    $$('input[name="labels"]', form).forEach((input) => {
      input.checked = wanted.has(input.value);
    });
  }

  function resetComposer() {
    form.reset();
    activeNoteId = null;
    form.action = "/notes";
    titleInput.value = "";
    editor.commands.setContent(EMPTY_DOC, { emitUpdate: false });
    contentInput.value = JSON.stringify(EMPTY_DOC);
    setColor("paper");
    setLabels([]);
    setFormError("");
    setBusy(false);
    if (dialogTitle) {
      dialogTitle.textContent = "new note";
    }
    if (dialogSubtitle) {
      dialogSubtitle.textContent = "make a small record of something.";
    }
  }

  function openDialog() {
    if (!dialog.open) {
      dialog.showModal();
    }
    window.requestAnimationFrame(() => {
      titleInput?.focus();
    });
  }

  function openNewNote() {
    resetComposer();
    const currentLabel = dialog.dataset.currentLabel;
    if (currentLabel) {
      const checkbox = form.querySelector(
        `input[name="labels"][value="${CSS.escape(currentLabel)}"]`
      );
      if (checkbox) {
        checkbox.checked = true;
      }
    }
    openDialog();
    editor.commands.focus("end");
  }

  async function openExistingNote(id) {
    setFormError("");
    try {
      const response = await fetch(`/api/notes/${encodeURIComponent(id)}`, {
        headers: { Accept: "application/json" },
        credentials: "same-origin",
      });
      if (response.status === 401 || response.redirected) {
        window.location.assign("/login");
        return;
      }
      if (!response.ok) {
        throw new Error("the note could not be loaded");
      }
      const note = await response.json();
      form.reset();
      activeNoteId = note.id;
      form.action = `/notes/${note.id}`;
      titleInput.value = note.title || "";
      editor.commands.setContent(note.content || EMPTY_DOC, { emitUpdate: false });
      syncContent();
      setColor(note.color || "paper");
      setLabels(note.label_ids || []);
      setFormError("");
      setBusy(false);
      if (dialogTitle) {
        dialogTitle.textContent = "edit note";
      }
      if (dialogSubtitle) {
        dialogSubtitle.textContent = "change what needs changing.";
      }
      openDialog();
    } catch (error) {
      showToast(error.message || "the note could not be loaded");
    }
  }

  async function uploadImage(file) {
    if (!file) {
      return;
    }
    if (!/^image\/(png|jpeg|webp|gif)$/.test(file.type)) {
      showToast("use a png, jpeg, webp or gif image");
      return;
    }
    if (file.size > MAX_IMAGE_BYTES) {
      showToast("images can be up to 8 MB");
      return;
    }

    const data = new FormData();
    data.append("file", file);
    const previousHelp = editorHelp?.textContent;
    setBusy(false, "uploading image…");
    try {
      const response = await fetch("/api/attachments", {
        method: "POST",
        body: data,
        headers: { Accept: "application/json" },
        credentials: "same-origin",
      });
      if (response.status === 401) {
        window.location.assign("/login");
        return;
      }
      const payload = await response.json().catch(() => ({}));
      if (!response.ok || !payload.url) {
        throw new Error(payload.error || "the image could not be uploaded");
      }
      const alt = (payload.name || file.name || "attached image").slice(0, 500);
      editor.chain().focus().setImage({ src: payload.url, alt }).run();
      syncContent();
    } catch (error) {
      showToast(error.message || "the image could not be uploaded");
    } finally {
      if (editorHelp) {
        editorHelp.textContent = previousHelp || "rich text · images up to 8 MB.";
      }
      if (imageInput) {
        imageInput.value = "";
      }
    }
  }

  function requestLink() {
    const previous = editor.getAttributes("link").href || "https://";
    const raw = window.prompt("link address", previous);
    if (raw === null) {
      return;
    }
    const href = raw.trim();
    if (!/^(https?:\/\/|mailto:)/i.test(href)) {
      showToast("links must start with http://, https:// or mailto:");
      return;
    }
    if (editor.state.selection.empty) {
      editor
        .chain()
        .focus()
        .insertContent({
          type: "text",
          text: href,
          marks: [{ type: "link", attrs: { href } }],
        })
        .run();
    } else {
      editor.chain().focus().extendMarkRange("link").setLink({ href }).run();
    }
    syncContent();
  }

  const toolbarActions = {
    bold: () => editor.chain().focus().toggleBold().run(),
    italic: () => editor.chain().focus().toggleItalic().run(),
    underline: () => editor.chain().focus().toggleUnderline().run(),
    heading: () => editor.chain().focus().toggleHeading({ level: 2 }).run(),
    bulletList: () => editor.chain().focus().toggleBulletList().run(),
    orderedList: () => editor.chain().focus().toggleOrderedList().run(),
    blockquote: () => editor.chain().focus().toggleBlockquote().run(),
    link: requestLink,
    image: () => imageInput?.click(),
    clear: () => editor.chain().focus().unsetAllMarks().clearNodes().run(),
  };

  $$("[data-editor-command]").forEach((button) => {
    const command = button.dataset.editorCommand;
    if (!toolbarActions[command]) {
      return;
    }
    button.addEventListener("click", (event) => {
      event.preventDefault();
      toolbarActions[command]();
      syncContent();
    });
  });

  function updateToolbar() {
    const states = {
      bold: editor.isActive("bold"),
      italic: editor.isActive("italic"),
      underline: editor.isActive("underline"),
      heading: editor.isActive("heading", { level: 2 }),
      bulletList: editor.isActive("bulletList"),
      orderedList: editor.isActive("orderedList"),
      blockquote: editor.isActive("blockquote"),
      link: editor.isActive("link"),
    };
    for (const [command, active] of Object.entries(states)) {
      const button = form.querySelector(
        `[data-editor-command="${command}"]`
      );
      if (!button) {
        continue;
      }
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-pressed", active ? "true" : "false");
    }
  }

  $$("[data-open-note]").forEach((button) => {
    button.addEventListener("click", (event) => {
      event.preventDefault();
      openNewNote();
    });
  });

  $$("[data-note-open]").forEach((button) => {
    button.addEventListener("click", (event) => {
      event.preventDefault();
      const id = button.dataset.noteId;
      if (id) {
        openExistingNote(id);
      }
    });
  });

  $$("[data-open-labels]").forEach((button) => {
    button.addEventListener("click", (event) => {
      event.preventDefault();
      const labelsDialog = $("#label-manager");
      if (labelsDialog && !labelsDialog.open) {
        labelsDialog.showModal();
      }
    });
  });

  $$("[data-close-dialog]").forEach((button) => {
    button.addEventListener("click", (event) => {
      event.preventDefault();
      button.closest("dialog")?.close();
    });
  });

  $$("dialog").forEach((element) => {
    element.addEventListener("click", (event) => {
      if (event.target === element) {
        element.close();
      }
    });
  });

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    syncContent();
    setFormError("");
    setBusy(true);
    try {
      const response = await fetch(form.action, {
        method: "POST",
        body: new FormData(form),
        headers: { Accept: "application/json" },
        credentials: "same-origin",
      });
      if (response.status === 401) {
        window.location.assign("/login");
        return;
      }
      const payload = await response.json().catch(() => ({}));
      if (!response.ok || !payload.ok) {
        throw new Error(payload.error || "the note could not be saved");
      }
      dialog.close();
      window.location.assign(payload.redirect || window.location.pathname);
    } catch (error) {
      setFormError(error.message || "the note could not be saved");
      setBusy(false);
    }
  });

  imageInput?.addEventListener("change", () => {
    uploadImage(imageInput.files?.[0]);
  });

  document.addEventListener("keydown", (event) => {
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter" && dialog.open) {
      event.preventDefault();
      form.requestSubmit();
    }
  });

  document.addEventListener(
    "submit",
    (event) => {
      const target = event.target;
      if (!(target instanceof HTMLFormElement)) {
        return;
      }
      const message = target.dataset.confirm;
      if (message && !window.confirm(message)) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    },
    true
  );

  $$("form[data-label-create]").forEach((labelForm) => {
    labelForm.addEventListener("submit", async (event) => {
      event.preventDefault();
      const errorElement = $("#label-form-error");
      if (errorElement) {
        errorElement.hidden = true;
      }
      try {
        const response = await fetch(labelForm.action, {
          method: "POST",
          body: new FormData(labelForm),
          headers: { Accept: "application/json" },
          credentials: "same-origin",
        });
        if (response.status === 401) {
          window.location.assign("/login");
          return;
        }
        const payload = await response.json().catch(() => ({}));
        if (!response.ok || !payload.ok) {
          throw new Error(payload.error || "the label could not be added");
        }
        window.location.assign(payload.redirect || window.location.pathname);
      } catch (error) {
        if (errorElement) {
          errorElement.textContent = error.message || "the label could not be added";
          errorElement.hidden = false;
        }
      }
    });
  });

  $$("form[data-label-delete]").forEach((labelForm) => {
    labelForm.addEventListener("submit", async (event) => {
      event.preventDefault();
      try {
        const response = await fetch(labelForm.action, {
          method: "POST",
          body: new FormData(labelForm),
          headers: { Accept: "application/json" },
          credentials: "same-origin",
        });
        if (response.status === 401) {
          window.location.assign("/login");
          return;
        }
        const payload = await response.json().catch(() => ({}));
        if (!response.ok || !payload.ok) {
          throw new Error(payload.error || "the label could not be deleted");
        }
        window.location.assign(payload.redirect || window.location.pathname);
      } catch (error) {
        showToast(error.message || "the label could not be deleted");
      }
    });
  });

  dialog.addEventListener("close", () => {
    if (activeNoteId === null) {
      editor.commands.setContent(EMPTY_DOC, { emitUpdate: false });
    }
    setFormError("");
    setBusy(false);
    if (dialogTitle) {
      dialogTitle.textContent = "new note";
    }
  });

  updateToolbar();
});
