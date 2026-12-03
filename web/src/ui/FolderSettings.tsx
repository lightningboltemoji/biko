// A folder's settings, or the workspace's (decisions/biko.md §2.4): what a
// new note in it starts as. It applies to the folders inside it too, unless
// they set their own, and lives in the workspace's index, so everyone in it
// shares it. Its sort order is set from the Sort menu beside the columns and
// on the folder's page, not here.

import { useSetAtom } from "jotai";
import { useEffect, useMemo, useRef, useState } from "react";
import type {
  NewNoteText,
  Placeholder,
  SpaceSummary,
  TemplateGuide,
  TreeItem,
} from "../core/types";
import { mountNotePreview } from "../editor/readOnly";
import { overlayAtom, toastAtom } from "../state/atoms";
import { biko } from "../state/biko";
import { previewTemplate, templateGuide } from "../wasm/pkg/biko_wasm";
import { useFolderSettings, utcOffset } from "./data";
import { Button, Dialog, Popover } from "./primitives";

type TemplateMode = "inherit" | "blank" | "custom";

/**
 * The note a template makes, as it will open: the rendered view itself,
 * smaller, on the page's ground, so it reads as a note and not a field.
 */
function TemplatePreview({ text, cursor, space }: { text: string; cursor: number; space: string }) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<ReturnType<typeof mountNotePreview> | null>(null);
  const latest = useRef({ text, cursor });
  latest.current = { text, cursor };
  useEffect(() => {
    if (!host.current) return;
    const v = mountNotePreview(host.current, { biko: biko(), space });
    v.show(latest.current.text, latest.current.cursor);
    view.current = v;
    return () => {
      v.destroy();
      view.current = null;
    };
  }, [space]);
  useEffect(() => {
    view.current?.show(text, cursor);
  }, [text, cursor]);
  return <div ref={host} className="c-tpl-preview" />;
}

/**
 * The placeholders and date tokens, each with what it makes now. They come
 * from biko-core, which fills templates in, so the Mac's dialog says the same.
 */
function guideNow(folder: string, workspace: string): TemplateGuide | null {
  try {
    return templateGuide(folder, workspace, Date.now(), utcOffset()) as TemplateGuide;
  } catch {
    return null;
  }
}

/** A placeholder button's tooltip: what it stands for, and what it makes now. */
const hint = (e: Placeholder) => (e.example ? `${e.meaning}: ${e.example}` : e.meaning);

/** Every date token, with what it makes now: what "See all" opens, as on the Mac. */
function DateTokens({
  at,
  onClose,
  folder,
  workspace,
}: {
  at: { x: number; y: number; above: boolean };
  onClose: () => void;
  folder: string;
  workspace: string;
}) {
  const guide = useMemo(() => guideNow(folder, workspace), [folder, workspace]);
  if (!guide) return null;
  return (
    <Popover at={at} above={at.above} onClose={onClose} width={420} label="Date tokens">
      <div className="max-h-[min(560px,72vh)] overflow-y-auto px-4 pt-3 pb-3.5">
        <div className="c-label">Date tokens</div>
        <p className="mt-1.5 mb-0 text-[12px] leading-[1.55] text-muted">
          In braces, alone or together. Text in [brackets] stays as written.
        </p>
        <table className="c-tokens mt-2">
          <tbody>
            {guide.formats.map((e) => (
              <tr key={e.text}>
                <td>{e.text}</td>
                <td>{e.example}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <table className="c-tokens c-tokens-grouped mt-3">
          <thead className="sr-only">
            <tr>
              <th>Stands for</th>
              <th>Tokens, and what each makes now</th>
            </tr>
          </thead>
          <tbody>
            {guide.tokens.map((g) => (
              <tr key={g.meaning}>
                <td>{g.meaning}</td>
                <td>
                  {g.tokens.map((t) => (
                    <span key={t.text} className="c-token">
                      <span className="text-ink">{t.text}</span> {t.example}
                    </span>
                  ))}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Popover>
  );
}

function Choice({
  name,
  checked,
  onChange,
  disabled,
  children,
}: {
  name: string;
  checked: boolean;
  onChange: () => void;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <label className={`c-choice ${checked ? "is-on" : ""} ${disabled ? "is-disabled" : ""}`}>
      <input
        type="radio"
        name={name}
        checked={checked}
        onChange={onChange}
        disabled={disabled}
        className="sr-only"
      />
      <span aria-hidden="true" className="c-radio" />
      <span className="min-w-0 flex-1">{children}</span>
    </label>
  );
}

export function FolderSettingsDialog({
  space,
  items,
  folder,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  folder: string | null;
}) {
  const setOverlay = useSetAtom(overlayAtom);
  const toast = useSetAtom(toastAtom);
  const close = () => setOverlay(null);
  const it = folder ? items.find((i) => i.id === folder) : undefined;
  const parent = it ? (it.parent ?? null) : undefined;
  const fs = useFolderSettings(space.id, folder);
  // What applies from above: the parent's (the workspace's at the top).
  const above = useFolderSettings(space.id, parent === undefined ? null : parent);
  const canWrite = space.role !== "viewer";
  const name = it?.title ?? space.name;
  const aboveName =
    parent === undefined
      ? ""
      : parent
        ? (items.find((i) => i.id === parent)?.title ?? "the folder above")
        : space.name;

  const own = fs?.own;
  const [mode, setMode] = useState<TemplateMode>(
    own?.template
      ? own.template.title.trim() || own.template.body.trim()
        ? "custom"
        : "blank"
      : folder
        ? "inherit"
        : "blank",
  );
  const inheritedTemplate = folder ? above?.template : null;
  const [title, setTitle] = useState(own?.template?.title ?? inheritedTemplate?.title ?? "");
  const [body, setBody] = useState(own?.template?.body ?? inheritedTemplate?.body ?? "");
  const lastField = useRef<HTMLInputElement | HTMLTextAreaElement | null>(null);
  const titleRef = useRef<HTMLInputElement>(null);
  const templateEnd = useRef<HTMLDivElement>(null);
  const [tokensAt, setTokensAt] = useState<{ x: number; y: number; above: boolean } | null>(null);
  const placeholders = useMemo(
    () => (mode === "custom" ? (guideNow(name, space.name)?.placeholders ?? []) : []),
    [mode, name, space.name],
  );

  const preview = useMemo<NewNoteText | null>(() => {
    if (mode !== "custom") return null;
    try {
      return previewTemplate(title, body, name, space.name, Date.now(), utcOffset()) as NewNoteText;
    } catch {
      return null;
    }
  }, [mode, title, body, name, space.name]);

  const insert = (text: string) => {
    const el = lastField.current ?? titleRef.current;
    if (!el) return;
    const a = el.selectionStart ?? el.value.length;
    const b = el.selectionEnd ?? a;
    const next = el.value.slice(0, a) + text + el.value.slice(b);
    if (el === titleRef.current) setTitle(next);
    else setBody(next);
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(a + text.length, a + text.length);
    });
  };

  const save = () => {
    try {
      biko().call((e) => {
        // The workspace's blank note is its default: nothing set.
        const template =
          mode === "custom"
            ? { title, body }
            : mode === "blank" && folder
              ? { title: "", body: "" }
              : null;
        const was = own?.template ?? null;
        const same =
          template?.title === was?.title && template?.body === was?.body && !template === !was;
        if (!same) e.setFolderTemplate(space.id, folder ?? undefined, template);
      });
      toast("Saved");
      close();
    } catch (err) {
      toast(String(err).replace(/^Error: /, ""));
    }
  };

  const aboveTemplate = inheritedTemplate
    ? `its template${above?.template_source === "own" ? "" : `, from ${above?.template_from ? (items.find((i) => i.id === above.template_from)?.title ?? "above") : space.name}`}`
    : "a blank note";

  return (
    <Dialog
      title={folder ? `${name} · settings` : `${space.name} · workspace settings`}
      onClose={close}
      width={600}
    >
      <form
        className="space-y-6 px-4 pt-2 pb-4"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <fieldset className="min-w-0 border-0 p-0">
          <legend className="c-label mb-2">New notes start as</legend>
          <div className="grid grid-cols-3 gap-1.5">
            {folder && (
              <Choice
                name="tpl"
                checked={mode === "inherit"}
                onChange={() => setMode("inherit")}
                disabled={!canWrite}
              >
                As {aboveName}
                <span className="block truncate font-mono text-[10.5px] text-muted">
                  {aboveTemplate}
                </span>
              </Choice>
            )}
            <Choice
              name="tpl"
              checked={mode === "blank"}
              onChange={() => setMode("blank")}
              disabled={!canWrite}
            >
              A blank note
            </Choice>
            <Choice
              name="tpl"
              checked={mode === "custom"}
              onChange={() => {
                setMode("custom");
                // Its fields, the placeholders and the preview in view, as the
                // Mac's does; the title stays in view too, as it's focused.
                requestAnimationFrame(() => {
                  templateEnd.current?.scrollIntoView({ block: "nearest" });
                  titleRef.current?.focus();
                });
              }}
              disabled={!canWrite}
            >
              A template
            </Choice>
          </div>

          {mode === "custom" && (
            <div className="mt-3 space-y-3">
              <div>
                <label htmlFor="tpl-title" className="c-label mb-1.5 block">
                  Title
                </label>
                <span className="c-field">
                  <span aria-hidden="true" className="font-mono text-[13px] text-faint">
                    #
                  </span>
                  <input
                    id="tpl-title"
                    ref={titleRef}
                    className="c-input text-[14px]"
                    value={title}
                    placeholder="Optional"
                    onFocus={(e) => {
                      lastField.current = e.currentTarget;
                    }}
                    onChange={(e) => setTitle(e.target.value)}
                    disabled={!canWrite}
                  />
                </span>
              </div>
              <div>
                <label htmlFor="tpl-body" className="c-label mb-1.5 block">
                  Body
                </label>
                <textarea
                  id="tpl-body"
                  className="c-area"
                  rows={5}
                  value={body}
                  placeholder={"## Morning\n\n## Evening\n\n- [ ] {cursor}"}
                  onFocus={(e) => {
                    lastField.current = e.currentTarget;
                  }}
                  onChange={(e) => setBody(e.target.value)}
                  disabled={!canWrite}
                />
              </div>
              <div className="flex flex-wrap items-center gap-1">
                {placeholders.map((x) => (
                  <button
                    key={x.text}
                    type="button"
                    className="c-chip c-chip-line font-mono !text-[11px]"
                    title={hint(x)}
                    disabled={!canWrite}
                    onClick={() => insert(x.text)}
                  >
                    {x.text}
                  </button>
                ))}
                <button
                  type="button"
                  className="c-textlink ml-1.5 text-[12px]"
                  aria-haspopup="dialog"
                  aria-expanded={tokensAt !== null}
                  onClick={(e) => {
                    // From the row's start; above it in the window's lower half.
                    const r = e.currentTarget.getBoundingClientRect();
                    const x = e.currentTarget.parentElement?.getBoundingClientRect().left ?? r.left;
                    const above = r.top > window.innerHeight / 2;
                    setTokensAt({ x, y: above ? r.top - 6 : r.bottom + 6, above });
                  }}
                >
                  See all
                </button>
              </div>
              {tokensAt && (
                <DateTokens
                  at={tokensAt}
                  onClose={() => setTokensAt(null)}
                  folder={name}
                  workspace={space.name}
                />
              )}
              {preview && (
                <div>
                  <div className="c-label mb-1.5">Preview</div>
                  <TemplatePreview text={preview.text} cursor={preview.cursor} space={space.id} />
                </div>
              )}
              {/* Clear of the sticky Save row when scrolled to. */}
              <div ref={templateEnd} aria-hidden="true" style={{ scrollMarginBottom: 72 }} />
            </div>
          )}
        </fieldset>

        {!canWrite && <p className="m-0 text-[12.5px] text-muted">View only</p>}
        <div className="sticky bottom-0 -mx-4 -mb-4 flex justify-end gap-2 border-t border-sel bg-pop px-4 py-3">
          <Button onClick={close}>Cancel</Button>
          <Button kind="primary" type="submit" disabled={!canWrite}>
            Save
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
