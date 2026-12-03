// Mirrors the serde types in biko-core's engine (externally tagged enums):
// change both together.

export type Id = string;

export interface TextChange {
  from: number;
  to: number;
  insert: string;
}

export interface Edit {
  changes: TextChange[];
  anchor: number;
  head: number;
}

export type HttpBody = "Empty" | { Json: string } | { Bytes: Uint8Array };

export interface HttpRequest {
  id: number;
  method: "Get" | "Post" | "Put" | "Delete";
  path: string;
  token: string | null;
  body: HttpBody;
}

export type ComputeJob =
  | { LoginFinish: { state: Uint8Array; password: string; response: Uint8Array } }
  | { RegistrationFinish: { state: Uint8Array; password: string; response: Uint8Array } };

export type Effect =
  | { Http: HttpRequest }
  | "WsOpen"
  | { WsSend: Uint8Array }
  | "WsClose"
  | { Compute: { id: number; job: ComputeJob } }
  | { Store: { key: string; value: Uint8Array } }
  | { Remove: { key: string } }
  | { RemovePrefix: { prefix: string } }
  | { LoadAll: { prefix: string } }
  | { Load: { id: number; key: string } }
  | { Event: EngineEvent };

export type AuthState =
  | { SignedOut: { username: string | null } }
  | "Unlocking"
  | { Unlocked: { account_id: Id; username: string } };

export type BannerKind = "rollback_detected" | "quota_exceeded" | "write_refused" | "session_ended";

export interface SyncStatus {
  online: boolean;
  pending: number;
  syncing: number;
}

export interface PresenceInfo {
  space: Id;
  note: Id;
  account: Id;
  name: string;
  selection: [number, number] | null;
}

export type EngineEvent =
  | { Auth: AuthState }
  | { PersistSession: { account_id: Id; username: string; token: string; account_key: Uint8Array } }
  | "ForgetSession"
  | { OpDone: { op: number; result: OpResult } }
  | "SpacesChanged"
  | { TreeChanged: { space: Id } }
  | { NoteChanged: { space: Id; note: Id; batches: TextChange[][] } }
  | { Status: SyncStatus }
  | { Banner: { kind: BannerKind; space: Id | null; active: boolean } }
  | { Presence: PresenceInfo }
  | { UploadState: { space: Id; attachment: Id; done: boolean; error: string | null } };

export type Role = "owner" | "editor" | "viewer";

export interface Device {
  id: Id;
  label: string;
  created_at: number;
  last_seen_at: number;
  current: boolean;
}

export interface Usage {
  used_bytes: number;
  quota_bytes: number | null;
}

export interface HistorySession {
  seq: number;
  first_seq: number;
  start: number;
  end: number;
  author: Id;
  author_name: string;
  entries: number;
  verified: boolean;
  name: string | null;
  /** Blank lines aren't counted. */
  added: number;
  removed: number;
}

export interface Member {
  account_id: Id;
  username: string;
  role: Role;
  is_me: boolean;
  safety_code: string;
  verified: boolean;
  key_changed: boolean;
}

export interface SafetyCheck {
  account_id: Id;
  username: string;
  safety_code: string;
  known: boolean;
  key_changed: boolean;
}

export type OpResult =
  | "Ok"
  | { Error: { code: string; message: string } }
  | { Space: Id }
  | { Bytes: Uint8Array }
  | { Sessions: Device[] }
  | { History: HistorySession[] }
  | { Members: Member[] }
  | { Usage: Usage }
  | { Imported: { notes: number; attachments: number } }
  | { Safety: SafetyCheck };

export interface SpaceSummary {
  id: Id;
  name: string;
  role: Role;
  shared: boolean;
  rollback: boolean;
  ready: boolean;
}

export interface TreeItem {
  id: string;
  parent: string | null;
  depth: number;
  kind: "folder" | "note";
  title: string;
  name: string;
  note: Id | null;
  has_children: boolean;
  created_at: number;
  updated_at: number;
  trashed_at: number | null;
  /** For a note, its log's newest entry; for a folder, its update time. */
  changed_at: number;
  changed_by: Id | null;
  changed_by_name: string | null;
  changed_by_me: boolean;
  unread: boolean;
}

export interface NoteInfo {
  space: Id;
  note: Id;
  node: string;
  title: string;
  path: string[];
  trashed: boolean;
  can_write: boolean;
}

export interface SearchHit {
  note: Id;
  node: string;
  title: string;
  path: string[];
  snippet: string;
  highlights: [number, number][];
  score: number;
}

export interface AttachmentInfo {
  id: Id;
  name: string;
  mime: string;
  size: number;
  image: [number, number] | null;
  uploading: boolean;
}

export interface SectionChange {
  kind: "added" | "changed" | "removed";
  number: string;
  title: string;
  slug: string;
  added: number;
  removed: number;
}

export interface Preview {
  text: string;
  spans: { kind: "same" | "added" | "removed"; text: string }[];
  sections: SectionChange[];
}

export interface OutlineItem {
  level: number;
  number: string;
  title: string;
  slug: string;
  /** UTF-16, as CodeMirror counts. */
  from: number;
  line: number;
}

export interface NoteStats {
  note: Id;
  words: number;
  preview: string;
}

export interface LineAuthor {
  account: Id | null;
  name: string | null;
  me: boolean;
  at: number;
}

export interface Template {
  id: string;
  name: string;
  body: string;
}

export type SortOrder =
  | "manual"
  | "name_asc"
  | "name_desc"
  | "created_desc"
  | "created_asc"
  | "changed_desc";

/** Placeholders unexpanded. */
export interface NoteTemplate {
  title: string;
  body: string;
}

export type SettingSource = "own" | "folder" | "workspace" | "default";

export interface FolderSettings {
  /** null: as the folder above. */
  own: { sort: SortOrder | null; template: NoteTemplate | null };
  sort: SortOrder;
  sort_source: SettingSource;
  sort_from: string | null;
  /** A blank template counts as none. */
  template: NoteTemplate | null;
  template_source: SettingSource;
  template_from: string | null;
}

export interface NewNoteText {
  text: string;
  /** UTF-16. */
  cursor: number;
}

export interface Sample {
  text: string;
  example: string;
}

/** `{cursor}` makes nothing. */
export interface Placeholder extends Sample {
  meaning: string;
}

/** From biko-core, so both apps explain templates the same way. */
export interface TemplateGuide {
  placeholders: Placeholder[];
  formats: Sample[];
  tokens: { meaning: string; tokens: Sample[] }[];
}

export class OpError extends Error {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

export function ok<T = unknown>(r: OpResult): T {
  if (r === "Ok") return undefined as T;
  if ("Error" in r) throw new OpError(r.Error.code, r.Error.message);
  return Object.values(r)[0] as T;
}
