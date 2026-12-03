// Widgets the rendered view draws in place of markdown source.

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
    // The list marker's column, its dot drawn by CSS.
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

/** An image: decrypted attachments are shown; anything else is a link. */
export class ImageWidget extends WidgetType {
  constructor(
    readonly url: string,
    readonly alt: string,
    readonly from: number,
    readonly ctx: WidgetContext,
  ) {
    super();
  }
  eq(o: ImageWidget) {
    return o.url === this.url && o.alt === this.alt && o.from === this.from;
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

/** A non-image attachment as a card; click to download. */
export class FileWidget extends WidgetType {
  constructor(
    readonly url: string,
    readonly label: string,
    readonly ctx: WidgetContext,
  ) {
    super();
  }
  eq(o: FileWidget) {
    return o.url === this.url && o.label === this.label;
  }
  toDOM() {
    const card = document.createElement("span");
    card.className = "cm-md-file";
    const id = attachmentId(this.url);
    const info = id ? attachmentInfo(this.ctx.biko, this.ctx.space, id) : null;
    const icon = document.createElement("span");
    icon.className = "cm-md-file-icon";
    const ext = (info?.name ?? this.label).split(".").pop()?.slice(0, 4).toUpperCase() ?? "";
    icon.textContent = ext.length && ext.length <= 4 ? ext : "FILE";
    const text = document.createElement("span");
    text.className = "cm-md-file-text";
    const name = document.createElement("span");
    name.className = "cm-md-file-name";
    name.textContent = info?.name ?? this.label;
    const meta = document.createElement("span");
    meta.className = "cm-md-file-meta";
    meta.textContent = info
      ? info.uploading
        ? "Uploading…"
        : humanSize(info.size)
      : "Not synced yet";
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

/** A GFM table, drawn as a grid while the cursor is outside it. */
export class TableWidget extends WidgetType {
  constructor(
    readonly rows: string[][],
    readonly align: ("left" | "center" | "right" | null)[],
    readonly from: number,
  ) {
    super();
  }
  eq(o: TableWidget) {
    return o.from === this.from && JSON.stringify(o.rows) === JSON.stringify(this.rows);
  }
  toDOM(view: EditorView) {
    const wrap = document.createElement("div");
    wrap.className = "cm-md-table";
    const table = document.createElement("table");
    this.rows.forEach((row, i) => {
      const tr = document.createElement("tr");
      for (const [j, cell] of row.entries()) {
        const td = document.createElement(i === 0 ? "th" : "td");
        td.textContent = stripInline(cell);
        const a = this.align[j];
        if (a) td.style.textAlign = a;
        tr.append(td);
      }
      table.append(tr);
    });
    wrap.append(table);
    wrap.addEventListener("mousedown", (e) => {
      e.preventDefault();
      view.dispatch({ selection: { anchor: this.from } });
      view.focus();
    });
    return wrap;
  }
  ignoreEvent() {
    return true;
  }
}

/** Inline markdown removed, for table cells. */
export function stripInline(s: string): string {
  return s
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/(\*\*|__)(.+?)\1/g, "$2")
    .replace(/(\*|_)(.+?)\1/g, "$2")
    .replace(/~~(.+?)~~/g, "$1")
    .replace(/`([^`]*)`/g, "$1")
    .replace(/\\([\\`*_{}[\]()#+\-.!|~])/g, "$1")
    .trim();
}
