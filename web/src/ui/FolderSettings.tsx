// A folder's settings, or the workspace's (decisions/biko.md §2.4): how it
// sorts what's in it, and what a new note in it starts as. Both apply to the
// folders inside it too, unless they set their own; both live in the
// workspace's index, so everyone in it shares them.

import { useSetAtom } from "jotai";
import { useMemo, useRef, useState } from "react";
import type { NewNoteText, SortOrder, SpaceSummary, TreeItem } from "../core/types";
import { overlayAtom, toastAtom } from "../state/atoms";
import { biko } from "../state/biko";
import { previewTemplate } from "../wasm/pkg/biko_wasm";
import { SORTS, sortLabel, useFolderSettings, utcOffset } from "./data";
import { Button, Dialog } from "./primitives";

type TemplateMode = "inherit" | "blank" | "custom";

/** Placeholders offered as buttons; the rest are in the help line. */
const INSERTS: { text: string; hint: string }[] = [
  { text: "{date}", hint: "2026-11-26" },
  { text: "{time}", hint: "14:05" },
  { text: "{weekday}", hint: "Thursday" },
  { text: "{YYYY}", hint: "year" },
  { text: "{MM}", hint: "month, 01–12" },
  { text: "{DD}", hint: "day, 01–31" },
  { text: "{MMMM}", hint: "November" },
  { text: "{Do}", hint: "26th" },
  { text: "{WW}", hint: "ISO week" },
  { text: "{folder}", hint: "this folder's name" },
  { text: "{cursor}", hint: "where the caret starts" },
];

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
      <span className="min-w-0">{children}</span>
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
  const [sort, setSort] = useState<SortOrder | null>(
    own?.sort ?? (folder ? null : (fs?.sort ?? "manual")),
  );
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
        // A folder's "as above" is no setting of its own; the workspace's
        // default is manual.
        const before = own?.sort ?? (folder ? null : "manual");
        if (sort !== before) e.setFolderSort(space.id, folder ?? undefined, sort ?? undefined);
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
      toast(`Saved ${folder ? `${name}'s` : `${space.name}'s`} settings`);
      close();
    } catch (err) {
      toast(String(err).replace(/^Error: /, ""));
    }
  };

  const aboveSort = above ? sortLabel(above.sort) : "Manual";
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
        <p className="text-[12.5px] leading-[1.55] text-muted">
          {folder
            ? `These apply in ${name} and the folders inside it, unless they set their own. Everyone in ${space.name} shares them.`
            : `These apply everywhere in ${space.name}, unless a folder sets its own. Everyone in the workspace shares them.`}
        </p>

        <fieldset className="min-w-0 border-0 p-0">
          <legend className="c-label mb-2">Sort</legend>
          <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-4">
            {folder && (
              <Choice
                name="sort"
                checked={sort === null}
                onChange={() => setSort(null)}
                disabled={!canWrite}
              >
                As {aboveName}
                <span className="block font-mono text-[10.5px] text-muted">{aboveSort}</span>
              </Choice>
            )}
            {SORTS.map((s) => (
              <Choice
                key={s.id}
                name="sort"
                checked={sort === s.id}
                onChange={() => setSort(s.id)}
                disabled={!canWrite}
              >
                {s.id === "manual" ? "Manual" : s.label}
                {s.id === "manual" && (
                  <span className="block font-mono text-[10.5px] text-muted">drag to arrange</span>
                )}
              </Choice>
            ))}
          </div>
          <p className="mt-1.5 mb-0 text-[12px] text-muted">Folders always come before notes.</p>
        </fieldset>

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
              <span className="block font-mono text-[10.5px] text-muted">an empty title</span>
            </Choice>
            <Choice
              name="tpl"
              checked={mode === "custom"}
              onChange={() => {
                setMode("custom");
                requestAnimationFrame(() => titleRef.current?.focus());
              }}
              disabled={!canWrite}
            >
              A template
              <span className="block font-mono text-[10.5px] text-muted">title and body</span>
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
                    placeholder="{YYYY}-{MM}-{DD}, or empty to type one each time"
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
              <div className="flex flex-wrap gap-1">
                {INSERTS.map((x) => (
                  <button
                    key={x.text}
                    type="button"
                    className="c-chip font-mono !text-[11px]"
                    title={x.hint}
                    disabled={!canWrite}
                    onClick={() => insert(x.text)}
                  >
                    {x.text}
                  </button>
                ))}
              </div>
              <p className="m-0 text-[12px] leading-[1.55] text-muted">
                Dates take Moment's tokens, alone or together: {"{YYYY-MM-DD}"}, {"{dddd, MMMM Do}"}
                , {"{[Week] W}"}. <span className="font-mono">mm</span> is minutes;{" "}
                <span className="font-mono">MM</span> is the month. Anything else in braces stays as
                written.
              </p>
              {preview && (
                <div>
                  <div className="c-label mb-1.5">A note made now</div>
                  <pre className="c-tpl-preview">
                    {preview.text.slice(0, preview.cursor)}
                    <span aria-hidden="true" className="c-tpl-caret" />
                    {preview.text.slice(preview.cursor)}
                  </pre>
                </div>
              )}
            </div>
          )}
        </fieldset>

        {!canWrite && (
          <p className="m-0 text-[12.5px] text-muted">
            Only people who can edit {space.name} can change these.
          </p>
        )}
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
