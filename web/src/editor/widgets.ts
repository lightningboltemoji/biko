import { type EditorView, WidgetType } from "@codemirror/view";
import type { Biko } from "../core/biko";
import {
  attachmentId,
  attachmentInfo,
  attachmentUrl,
  downloadAttachment,
  humanSize,
} from "./attachments";

export interface WidgetContext {
  biko: Biko;
  space: string;
}

export class CheckboxWidget extends WidgetType {
  constructor(
    readonly checked: boolean,
    readonly pos: number,
  ) {
    super();
  }
  eq(o: CheckboxWidget) {
    return o.checked === this.checked && o.pos === this.pos;
  }
  toDOM() {
    const box = document.createElement("span");
    box.className = `cm-md-checkbox${this.checked ? " is-checked" : ""}`;
    box.setAttribute("role", "checkbox");
    box.setAttribute("aria-checked", String(this.checked));
    box.dataset.pos = String(this.pos);
    return box;
  }
  ignoreEvent() {
    return false;
  }
}

export class BulletWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    // Its dot is drawn by CSS.
    const s = document.createElement("span");
    s.className = "cm-md-bullet";
    s.setAttribute("aria-hidden", "true");
    return s;
  }
}

export class RuleWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const s = document.createElement("span");
    s.className = "cm-md-rule";
    return s;
  }
}

export class FenceWidget extends WidgetType {
  constructor(readonly lang: string) {
    super();
  }
  eq(o: FenceWidget) {
    return o.lang === this.lang;
  }
  toDOM() {
    const s = document.createElement("span");
    s.className = "cm-md-fence-label";
    s.textContent = this.lang;
    return s;
  }
}

export class ImageWidget extends WidgetType {
  constructor(
    readonly url: string,
    readonly alt: string,
    readonly ctx: WidgetContext,
  ) {
    super();
  }
  eq(o: ImageWidget) {
    return o.url === this.url && o.alt === this.alt;
  }
  toDOM(view: EditorView) {
    const wrap = document.createElement("span");
    wrap.className = "cm-md-image";
    const id = attachmentId(this.url);
    if (!id) {
      wrap.classList.add("is-external");
      wrap.textContent = this.alt || this.url;
      wrap.title = this.url;
      return wrap;
    }
    const info = attachmentInfo(this.ctx.biko, this.ctx.space, id);
    if (info?.image) {
      const [w, h] = info.image;
      wrap.style.aspectRatio = `${w} / ${h}`;
      wrap.style.width = `${Math.min(w, 640)}px`;
    }
    if (info && !info.mime.startsWith("image/")) {
      return new FileWidget(this.url, this.alt, this.ctx).toDOM();
    }
    wrap.classList.add("is-loading");
    attachmentUrl(this.ctx.biko, this.ctx.space, id).then(
      (src) => {
        const img = document.createElement("img");
        img.src = src;
        img.alt = this.alt;
        img.draggable = false;
        img.onload = () => {
          wrap.classList.remove("is-loading");
          wrap.style.aspectRatio = "";
          view.requestMeasure();
        };
        wrap.replaceChildren(img);
      },
      () => {
        wrap.classList.remove("is-loading");
        wrap.classList.add("is-missing");
        wrap.textContent = info?.uploading === false ? "Image unavailable" : "Image not synced yet";
      },
    );
    return wrap;
  }
  get estimatedHeight() {
    return 200;
  }
  ignoreEvent() {
    return false;
  }
}

/** An attachment's image, or its file card, below the line its source is on. */
export class AttachmentWidget extends WidgetType {
  constructor(readonly shown: ImageWidget | FileWidget) {
    super();
  }
  eq(o: AttachmentWidget) {
    const [a, b] = [this.shown, o.shown];
    if (a instanceof ImageWidget) return b instanceof ImageWidget && a.eq(b);
    return b instanceof FileWidget && a.eq(b);
  }
  toDOM(view: EditorView) {
    const block = document.createElement("div");
    block.className = "cm-md-attachment";
    block.append(this.shown.toDOM(view));
    return block;
  }
  get estimatedHeight() {
    return this.shown instanceof ImageWidget ? this.shown.estimatedHeight : 62;
  }
  ignoreEvent(e: Event) {
    return e.type === "mousedown" && !!(e.target as Element).closest?.(".cm-md-file");
  }
}

export class FileWidget extends WidgetType {
  constructor(
    readonly url: string,
    readonly label: string,
    readonly ctx: WidgetContext,
  ) {
    super();
    const id = attachmentId(url);
    const info = id ? attachmentInfo(ctx.biko, ctx.space, id) : null;
    this.name = info?.name ?? label;
    this.meta = info ? (info.uploading ? "Uploading…" : humanSize(info.size)) : "Not synced yet";
  }
  /** What the card says, as it was when it was made: a card made since an
   *  upload finished isn't equal to one made before. */
  readonly name: string;
  readonly meta: string;
  eq(o: FileWidget) {
    return o.url === this.url && o.name === this.name && o.meta === this.meta;
  }
  toDOM() {
    const card = document.createElement("span");
    card.className = "cm-md-file";
    const id = attachmentId(this.url);
    const icon = document.createElement("span");
    icon.className = "cm-md-file-icon";
    const ext = this.name.split(".").pop()?.slice(0, 4).toUpperCase() ?? "";
    icon.textContent = ext.length && ext.length <= 4 ? ext : "FILE";
    const text = document.createElement("span");
    text.className = "cm-md-file-text";
    const name = document.createElement("span");
    name.className = "cm-md-file-name";
    name.textContent = this.name;
    const meta = document.createElement("span");
    meta.className = "cm-md-file-meta";
    meta.textContent = this.meta;
    text.append(name, meta);
    card.append(icon, text);
    if (id) {
      card.addEventListener("mousedown", (e) => {
        if (e.button !== 0 || e.altKey) return;
        e.preventDefault();
        void downloadAttachment(this.ctx.biko, this.ctx.space, id);
      });
    }
    return card;
  }
  ignoreEvent(e: Event) {
    return e.type === "mousedown";
  }
}
