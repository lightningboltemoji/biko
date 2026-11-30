// Share (decisions/biko.md §2.6): the workspace is what's shared. Add people by
// username with a role, compare safety codes, change roles, remove people, and
// copy a link that opens at the heading you're on.

import { useAtomValue, useSetAtom } from "jotai";
import { type FormEvent, useState } from "react";
import { type Member, ok, type Role, type SafetyCheck, type SpaceSummary } from "../core/types";
import { authAtom, membersAtom, store, toastAtom } from "../state/atoms";
import { biko } from "../state/biko";
import { editorView, outlineAtom, sectionAtom } from "../state/editor";
import type { BikoEngine } from "../wasm/pkg/biko_wasm";
import type { Actions } from "./actions";
import { refreshMembers, useMembers } from "./data";
import { Icon } from "./icons";
import { keys, label } from "./keys";
import { colorOf, initial } from "./people";
import { menuAtButton, Popover, useMenu } from "./primitives";

const ROLE: Record<Role, string> = { owner: "owner", editor: "can edit", viewer: "can view" };

/** The heading the reader is on, for a link that opens there. */
export function currentSlug(): string | undefined {
  const s = store.get(sectionAtom);
  if (s < 0 || !editorView.current) return undefined;
  return store.get(outlineAtom)[s]?.slug;
}

export function Share({
  space,
  note,
  act,
  onClose,
}: {
  space: SpaceSummary;
  note: string | null;
  act: Actions;
  onClose: () => void;
}) {
  const members = useMembers(space.id);
  const me = useAtomValue(authAtom).accountId;
  const toast = useSetAtom(toastAtom);
  const setMembers = useSetAtom(membersAtom);
  const isOwner = space.role === "owner";
  const roleMenu = useMenu();
  const slug = note ? currentSlug() : undefined;

  const run = async (f: (e: BikoEngine, op: number) => void) => {
    try {
      const v = ok<Member[] | undefined>(await biko().op(f));
      if (Array.isArray(v)) setMembers((all) => ({ ...all, [space.id]: v }));
      else void refreshMembers(space.id);
    } catch (err) {
      toast(err instanceof Error ? err.message : String(err));
    }
  };

  const at = { x: window.innerWidth - 400 - 136, y: 38 };
  return (
    <Popover at={at} onClose={onClose} width={400} label={`Share ${space.name}`}>
      <div className="flex items-baseline gap-2.5 px-4 pt-3.5 pb-1">
        <span className="text-[13px] font-semibold text-head">Share</span>
        <span className="truncate font-mono text-[11px] text-muted">{space.name}</span>
      </div>
      <p className="m-0 px-4 text-[12.5px] leading-normal text-muted">
        Everyone in {space.name} can see every note in it, and its history.
      </p>

      {isOwner && <Invite space={space.id} />}

      <div className="c-label px-4 pt-2.5 pb-0.5">People with access · {members.length}</div>
      <div className="pb-2">
        {members.map((m) => (
          <div key={m.account_id} className="px-4 py-1.5">
            <div className="flex items-center gap-2.5">
              <span
                aria-hidden="true"
                className="c-avatar h-[26px] w-[26px] text-[11px]"
                style={{ background: colorOf(m.account_id, me), boxShadow: "none" }}
              >
                {initial(m.is_me ? "You" : m.username)}
              </span>
              <span className="flex min-w-0 flex-1 flex-col gap-px">
                <span className="text-[13px] text-ink">
                  {m.is_me ? "You" : m.username}
                  {!m.is_me && m.verified && !m.key_changed && (
                    <span className="ml-1.5 inline-flex items-center gap-0.5 font-mono text-[10.5px] text-ok">
                      <Icon name="check" size={10} /> verified
                    </span>
                  )}
                </span>
                {!m.is_me ? (
                  <span
                    className="font-mono text-[11px] tracking-[0.06em] text-muted"
                    title="Compare this code with them, in person or by call"
                  >
                    {m.safety_code}
                  </span>
                ) : (
                  <span className="font-mono text-[11px] text-muted">{ROLE[m.role]}</span>
                )}
              </span>
              {!m.is_me &&
                (isOwner && m.role !== "owner" ? (
                  <button
                    type="button"
                    className="c-ib h-6 gap-1 px-1.5 text-[12px] text-ink2"
                    aria-label={`Role for ${m.username}: ${ROLE[m.role]}. Change`}
                    aria-haspopup="menu"
                    onClick={(e) =>
                      roleMenu.open(menuAtButton(e.currentTarget, true, 180), [
                        {
                          label: "Can edit",
                          checked: m.role === "editor",
                          onSelect: () =>
                            void run((en, op) => en.setRole(op, space.id, m.account_id, "editor")),
                        },
                        {
                          label: "Can view",
                          checked: m.role === "viewer",
                          onSelect: () =>
                            void run((en, op) => en.setRole(op, space.id, m.account_id, "viewer")),
                        },
                        "separator",
                        {
                          label: "Remove",
                          danger: true,
                          onSelect: () =>
                            void run((en, op) => en.removeMember(op, space.id, m.account_id)),
                        },
                      ])
                    }
                  >
                    {ROLE[m.role]}
                    <Icon name="chevronDown" size={10} />
                  </button>
                ) : (
                  <span className="text-[12px] text-muted">{ROLE[m.role]}</span>
                ))}
            </div>
            {!m.is_me && !m.verified && (
              <div className="mt-1 ml-9 flex items-center gap-2">
                <button
                  type="button"
                  className="text-[12px] text-ink2 underline decoration-sep underline-offset-[3px] hover:text-ink"
                  onClick={() => {
                    const same = biko().call((e) =>
                      e.verifyMember(space.id, m.account_id, m.safety_code),
                    );
                    if (!same)
                      toast("Their keys changed while you were comparing. Compare the new code.");
                    void refreshMembers(space.id);
                  }}
                >
                  Codes match: mark verified
                </button>
              </div>
            )}
            {m.key_changed && (
              <p className="m-0 mt-1 ml-9 text-[12px] leading-normal text-danger">
                {m.username}'s keys changed since you first saw them. Compare the code before
                sharing anything new.
              </p>
            )}
          </div>
        ))}
        {!isOwner && (
          <div className="px-4 pt-1">
            <button
              type="button"
              className="c-btn c-btn-danger h-7"
              onClick={() => {
                const mine = members.find((m) => m.is_me);
                if (mine)
                  void run((en, op) => en.removeMember(op, space.id, mine.account_id)).then(
                    onClose,
                  );
              }}
            >
              Leave {space.name}
            </button>
          </div>
        )}
      </div>
      {roleMenu.render(180)}

      <div className="border-t border-sel px-4 pt-3 pb-3.5">
        <div className="c-label mb-2">General access</div>
        <div className="flex items-center gap-2.5">
          <span
            aria-hidden="true"
            className="grid h-[26px] w-[26px] flex-none place-items-center rounded-md bg-press text-ink2"
          >
            <Icon name="lock" size={14} />
          </span>
          <span className="flex min-w-0 flex-col gap-px">
            <span className="text-[13px] text-ink">Only people with access</span>
            <span className="font-mono text-[11px] text-muted">
              notes are sealed for these people alone
            </span>
          </span>
        </div>
      </div>

      {note && (
        <div className="flex items-center gap-3 border-t border-sel px-4 pt-2.5 pb-3">
          <button
            type="button"
            className="c-btn h-[30px] flex-none pr-2"
            onClick={() => {
              act.copyLink(note, slug);
              onClose();
            }}
          >
            <Icon name="link" size={13} />
            Copy link
            <kbd className="c-kbd">{label(keys.copyLink)}</kbd>
          </button>
          <span className="min-w-0 font-mono text-[11px] leading-[1.45] text-muted">
            links open at the heading you're on
            {slug && (
              <>
                {" · "}
                <span className="text-ink2">#{slug}</span>
              </>
            )}
          </span>
        </div>
      )}
    </Popover>
  );
}

function Invite({ space }: { space: string }) {
  const [username, setUsername] = useState("");
  const [role, setRole] = useState<Role>("editor");
  const [check, setCheck] = useState<SafetyCheck | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const setMembers = useSetAtom(membersAtom);
  const menu = useMenu();

  const lookUp = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setBusy(true);
    try {
      setCheck(ok<SafetyCheck>(await biko().op((en, op) => en.checkUser(op, username.trim()))));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };
  const add = async () => {
    setBusy(true);
    try {
      const list = ok<Member[]>(
        await biko().op((en, op) => en.addMember(op, space, username.trim(), role)),
      );
      setMembers((all) => ({ ...all, [space]: list }));
      setCheck(null);
      setUsername("");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="px-4 pt-3.5 pb-1.5">
      <form onSubmit={lookUp}>
        <label htmlFor="share-add" className="c-label mb-1.5 block">
          Add people
        </label>
        <div className="flex gap-1.5">
          <div className="c-field min-w-0 flex-1 pr-[3px]">
            <input
              id="share-add"
              value={username}
              onChange={(e) => {
                setUsername(e.target.value);
                setCheck(null);
              }}
              placeholder="Username"
              autoCapitalize="off"
              autoComplete="off"
              spellCheck={false}
            />
            <button
              type="button"
              className="c-ib h-6 gap-1 px-1.5 text-[12px] whitespace-nowrap text-ink2"
              aria-haspopup="menu"
              aria-label={`Role for people you add: ${ROLE[role]}`}
              onClick={(e) =>
                menu.open(menuAtButton(e.currentTarget, true, 160), [
                  {
                    label: "Can edit",
                    checked: role === "editor",
                    onSelect: () => setRole("editor"),
                  },
                  {
                    label: "Can view",
                    checked: role === "viewer",
                    onSelect: () => setRole("viewer"),
                  },
                ])
              }
            >
              {role === "editor" ? "Can edit" : "Can view"}
              <Icon name="chevronDown" size={10} />
            </button>
          </div>
          <button
            type="submit"
            className="c-btn c-btn-primary h-8 px-3.5"
            disabled={busy || !username.trim()}
          >
            Invite
          </button>
        </div>
      </form>
      {menu.render(160)}
      {error && <p className="m-0 mt-2 text-[12.5px] text-danger">{error}</p>}
      {check && (
        <div className="mt-3 rounded-lg border border-ctl bg-page p-3">
          <p className="m-0 text-[12.5px] text-ink2">
            Your safety code with <span className="font-medium text-ink">{check.username}</span>:
          </p>
          <p className="my-2 font-mono text-[15px] tracking-[0.12em] text-head">
            {check.safety_code}
          </p>
          <p className="m-0 text-[12px] leading-normal text-muted">
            Ask {check.username} to read theirs to you. If the codes match, nobody is standing
            between you.
          </p>
          {check.key_changed && (
            <p className="m-0 mt-2 text-[12px] text-danger">
              These keys differ from the ones you saw for {check.username} before.
            </p>
          )}
          <div className="mt-3 flex justify-end gap-2">
            <button type="button" className="c-btn" onClick={() => setCheck(null)}>
              Cancel
            </button>
            <button
              type="button"
              className="c-btn c-btn-primary"
              onClick={() => void add()}
              disabled={busy}
            >
              Share with {check.username}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
