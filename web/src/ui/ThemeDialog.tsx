// A custom theme: six colours, each picked or typed, or all six pasted at
// once as a theme code. The window wears them while the dialog is open, and
// goes back if it's cancelled.

import { useAtomValue, useSetAtom } from "jotai";
import { useEffect, useRef, useState } from "react";
import { overlayAtom, store, toastAtom } from "../state/atoms";
import { applyTheme, chooseTheme, seedsOf, themeAtom } from "../state/theme";
import { Icon } from "./icons";
import { Bubble, Button, Dialog } from "./primitives";
import {
  normalizeHex,
  PRESETS,
  parseTheme,
  SEED_LABELS,
  SEEDS,
  type Seed,
  type Seeds,
  sameTheme,
  themeCode,
  themeWarnings,
} from "./theme";

export function ThemeDialog() {
  const choice = useAtomValue(themeAtom);
  const setOverlay = useSetAtom(overlayAtom);
  const toast = useSetAtom(toastAtom);
  const [seeds, setSeeds] = useState<Seeds>(() => choice.custom ?? seedsOf(choice));
  const warnings = themeWarnings(seeds);

  // Whole themes (opening, a preset, a paste) fade in; a colour being picked
  // or typed changes at once, so the window keeps up with the picker.
  const fadeNext = useRef(true);
  const setWhole = (s: Seeds) => {
    fadeNext.current = true;
    setSeeds(s);
  };
  useEffect(() => {
    applyTheme(seeds, fadeNext.current);
    fadeNext.current = false;
  }, [seeds]);
  // However the dialog goes, the window wears the chosen theme after it.
  useEffect(() => () => applyTheme(seedsOf(store.get(themeAtom)), true), []);

  const cancel = () => setOverlay(null);
  const save = () => {
    chooseTheme({ id: "custom", custom: seeds });
    setOverlay(null);
  };
  const set = (k: Seed, v: string) => setSeeds((s) => ({ ...s, [k]: v }));

  return (
    <Dialog title="Custom theme" onClose={cancel} width={460}>
      <form
        className="space-y-4 p-4 pt-2"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <StartFrom seeds={seeds} onPick={setWhole} />

        <div className="grid grid-cols-2 gap-x-4 gap-y-3">
          {SEEDS.map((k) => (
            <ColorField
              key={k}
              label={SEED_LABELS[k]}
              value={seeds[k]}
              warn={warnings.some((w) => w.seed === k)}
              onChange={(v) => set(k, v)}
            />
          ))}
        </div>

        {warnings.length > 0 && (
          <ul className="list-none space-y-1 text-[12px] leading-[1.5] text-ink2">
            {warnings.map((w) => (
              <li key={w.seed} className="flex gap-2">
                <Icon name="warn" size={13} className="mt-[2px] flex-none text-accent" />
                {w.text}
              </li>
            ))}
          </ul>
        )}

        <ShareField
          seeds={seeds}
          onPaste={setWhole}
          onCopy={() => {
            void navigator.clipboard?.writeText(themeCode(seeds));
            toast("Theme copied");
          }}
        />

        <div className="flex justify-end gap-2">
          <Button onClick={cancel}>Cancel</Button>
          <Button kind="primary" type="submit">
            Use theme
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** The presets as swatches, named beside the label when pointed at. */
function StartFrom({ seeds, onPick }: { seeds: Seeds; onPick: (s: Seeds) => void }) {
  const [pointed, setPointed] = useState<string | null>(null);
  const match = PRESETS.find((p) => sameTheme(p.seeds, seeds));
  return (
    <div>
      <div className="mb-1 flex items-baseline gap-2">
        <span className="c-label">Start from</span>
        <span className="text-[12px] text-muted">{pointed ?? match?.name}</span>
      </div>
      <div className="-ml-1 flex flex-wrap gap-1">
        {PRESETS.map((p) => (
          <button
            key={p.id}
            type="button"
            aria-label={`Start from ${p.name}`}
            aria-pressed={match === p}
            className={`c-bubble-button ${match === p ? "is-on" : ""}`}
            onMouseEnter={() => setPointed(p.name)}
            onMouseLeave={() => setPointed(null)}
            onFocus={() => setPointed(p.name)}
            onBlur={() => setPointed(null)}
            onClick={() => onPick(p.seeds)}
          >
            <Bubble colors={[p.seeds.page, p.seeds.ink, p.seeds.accent]} />
          </button>
        ))}
      </div>
    </div>
  );
}

/** One colour: the system picker, and the hex to type or paste into. */
function ColorField({
  label,
  value,
  warn,
  onChange,
}: {
  label: string;
  value: string;
  warn: boolean;
  onChange: (hex: string) => void;
}) {
  // What's typed, which may be half a colour; it follows `value` when that
  // changes from elsewhere (the picker, a paste, a preset).
  const [text, setText] = useState(value);
  useEffect(() => setText((t) => (normalizeHex(t) === value ? t : value)), [value]);
  const id = `theme-${label.replace(/\W+/g, "-").toLowerCase()}`;
  return (
    <div>
      <label htmlFor={id} className="c-label mb-1.5 flex items-center gap-1.5">
        {label}
        {warn && <Icon name="warn" size={11} className="text-accent" />}
      </label>
      <div className="flex items-center gap-2">
        <input
          type="color"
          aria-label={`${label}, picker`}
          className="c-color"
          value={value.toLowerCase()}
          onChange={(e) => onChange(normalizeHex(e.target.value) ?? value)}
        />
        <span className="c-field min-w-0 flex-1">
          <input
            id={id}
            className="c-input w-0 font-mono"
            spellCheck={false}
            autoComplete="off"
            value={text}
            onChange={(e) => {
              setText(e.target.value);
              const hex = normalizeHex(e.target.value);
              if (hex) onChange(hex);
            }}
            onBlur={() => setText(value)}
          />
        </span>
      </div>
    </div>
  );
}

/** The theme's code, to copy, or to paste over with one someone sent. */
function ShareField({
  seeds,
  onPaste,
  onCopy,
}: {
  seeds: Seeds;
  onPaste: (s: Seeds) => void;
  onCopy: () => void;
}) {
  const [text, setText] = useState(() => themeCode(seeds));
  useEffect(
    () =>
      setText((t) => {
        const parsed = parseTheme(t);
        return parsed && sameTheme(parsed, seeds) ? t : themeCode(seeds);
      }),
    [seeds],
  );
  return (
    <div>
      <label htmlFor="theme-share" className="c-label mb-1.5 block">
        Share
      </label>
      <div className="flex items-center gap-2">
        <span className="c-field min-w-0 flex-1">
          <input
            id="theme-share"
            className="c-input w-0 font-mono !text-[12px]"
            aria-describedby="theme-share-hint"
            spellCheck={false}
            autoComplete="off"
            value={text}
            onFocus={(e) => e.currentTarget.select()}
            onChange={(e) => {
              setText(e.target.value);
              const parsed = parseTheme(e.target.value);
              if (parsed) onPaste(parsed);
            }}
            onBlur={() => setText(themeCode(seeds))}
          />
        </span>
        <Button onClick={onCopy}>Copy</Button>
      </div>
      <span id="theme-share-hint" className="mt-1.5 block text-[12px] leading-[1.5] text-muted">
        Or paste a theme here.
      </span>
    </div>
  );
}
