// Stroke icons on a 24-unit grid. Each is decorative (aria-hidden): the
// control around it carries the name.

export type IconName =
  | "note"
  | "folder"
  | "search"
  | "plus"
  | "close"
  | "chevronDown"
  | "chevronUp"
  | "chevronRight"
  | "chevronLeft"
  | "pin"
  | "pinFilled"
  | "clock"
  | "history"
  | "focus"
  | "unfocus"
  | "outline"
  | "trash"
  | "share"
  | "move"
  | "duplicate"
  | "rename"
  | "link"
  | "more"
  | "tag"
  | "lock"
  | "people"
  | "warn"
  | "check"
  | "back"
  | "forward"
  | "restore"
  | "download"
  | "upload"
  | "settings"
  | "template"
  | "home"
  | "workspace"
  | "newNote"
  | "newFolder"
  | "sort";

const PATHS: Record<IconName, React.ReactNode> = {
  note: (
    <>
      <path d="M14 3.5H7a1.5 1.5 0 0 0-1.5 1.5v14A1.5 1.5 0 0 0 7 20.5h10a1.5 1.5 0 0 0 1.5-1.5V8z" />
      <path d="M14 3.5V8h4.5" />
    </>
  ),
  folder: (
    <path d="M3.5 7.5a2 2 0 0 1 2-2h3.6l2 2h7.4a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z" />
  ),
  search: (
    <>
      <circle cx="11" cy="11" r="6.5" />
      <path d="M20 20l-4.2-4.2" />
    </>
  ),
  plus: <path d="M12 5v14M5 12h14" />,
  close: <path d="M6 6l12 12M18 6L6 18" />,
  chevronDown: <path d="M6 9l6 6 6-6" />,
  chevronUp: <path d="M6 15l6-6 6 6" />,
  chevronRight: <path d="M9 6l6 6-6 6" />,
  chevronLeft: <path d="M15 6l-6 6 6 6" />,
  pin: (
    <>
      <path d="M9 3.5h6" />
      <path d="M10 3.5v5.2L7 12.5h10l-3-3.8V3.5" />
      <path d="M12 12.5v8" />
    </>
  ),
  pinFilled: (
    <>
      <path d="M9 3.5h6" />
      <path fill="currentColor" d="M10 3.5v5.2L7 12.5h10l-3-3.8V3.5" />
      <path d="M12 12.5v8" />
    </>
  ),
  clock: (
    <>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3 2" />
    </>
  ),
  history: <path d="M4 12a8 8 0 1 0 2.4-5.7L4 8.6M4 4v4.6h4.6M12 8v4.2l2.8 1.8" />,
  focus: <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />,
  unfocus: <path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" />,
  outline: (
    <>
      <rect x="3.5" y="4.5" width="17" height="15" rx="2" />
      <path d="M9.5 4.5v15" />
    </>
  ),
  trash: <path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l1 12.5h9l1-12.5" />,
  share: (
    <path d="M12 3.5v11M8 7.5l4-4 4 4M6 11.5v7a1.5 1.5 0 0 0 1.5 1.5h9a1.5 1.5 0 0 0 1.5-1.5v-7" />
  ),
  move: (
    <path d="M3.5 7.5a2 2 0 0 1 2-2h3.6l2 2h7.4a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2zM9.5 13h6M13 10.5l2.5 2.5-2.5 2.5" />
  ),
  duplicate: (
    <path d="M10 8h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2zM16 8V5.5A1.5 1.5 0 0 0 14.5 4h-9A1.5 1.5 0 0 0 4 5.5v9A1.5 1.5 0 0 0 5.5 16H8" />
  ),
  rename: <path d="M4 20h4L19 9l-4-4L4 16zM13.5 6.5l4 4" />,
  link: (
    <path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1" />
  ),
  more: (
    <>
      <circle cx="5.5" cy="12" r="1.3" fill="currentColor" stroke="none" />
      <circle cx="12" cy="12" r="1.3" fill="currentColor" stroke="none" />
      <circle cx="18.5" cy="12" r="1.3" fill="currentColor" stroke="none" />
    </>
  ),
  tag: (
    <>
      <path d="M20 13.2l-6.8 6.8a1.6 1.6 0 0 1-2.3 0L4 13.1V4h9.1l6.9 6.9a1.6 1.6 0 0 1 0 2.3z" />
      <circle cx="8.5" cy="8.5" r="1.2" fill="currentColor" stroke="none" />
    </>
  ),
  lock: (
    <>
      <rect x="5" y="10.5" width="14" height="9.5" rx="2" />
      <path d="M8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5" />
    </>
  ),
  people: (
    <>
      <circle cx="9" cy="8.5" r="3" />
      <path d="M3.5 19a5.5 5.5 0 0 1 11 0" />
      <path d="M15.5 5.8a3 3 0 0 1 0 5.4M17 14a5.5 5.5 0 0 1 3.5 5" />
    </>
  ),
  warn: (
    <>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5v5.5M12 16.2v.3" />
    </>
  ),
  check: <path d="M5 12.5l4.5 4.5L19 7.5" />,
  back: <path d="M15 6l-6 6 6 6" />,
  forward: <path d="M9 6l6 6-6 6" />,
  restore: <path d="M9 14L4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H11" />,
  download: <path d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19.5h14" />,
  upload: <path d="M12 15V4M7.5 8.5L12 4l4.5 4.5M5 19.5h14" />,
  settings: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M12 3.5v2.2M12 18.3v2.2M20.5 12h-2.2M5.7 12H3.5M18 6l-1.6 1.6M7.6 16.4L6 18M18 18l-1.6-1.6M7.6 7.6L6 6" />
    </>
  ),
  template: (
    <>
      <path d="M14 3.5H7a1.5 1.5 0 0 0-1.5 1.5v14A1.5 1.5 0 0 0 7 20.5h10a1.5 1.5 0 0 0 1.5-1.5V8z" />
      <path d="M14 3.5V8h4.5M9 12.5h6M9 16h4" />
    </>
  ),
  newNote: (
    <>
      <path d="M13 3.5H7a1.5 1.5 0 0 0-1.5 1.5v14A1.5 1.5 0 0 0 7 20.5h5" />
      <path d="M13 3.5l5.5 5.5V12M13 3.5V9h5.5M18 15v6M15 18h6" />
    </>
  ),
  newFolder: (
    <>
      <path d="M11 18.5H5.5a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2h3.6l2 2h7.4a2 2 0 0 1 2 2V12" />
      <path d="M18 14.5v6M15 17.5h6" />
    </>
  ),
  sort: <path d="M7 5v14M4 16l3 3 3-3M14 6h6M14 11h4.5M14 16h3" />,
  home: (
    <>
      <path d="M4 10.5L12 4l8 6.5" />
      <path d="M6 9v9.5A1.5 1.5 0 0 0 7.5 20h9a1.5 1.5 0 0 0 1.5-1.5V9" />
      <path d="M10 20v-5.5h4V20" />
    </>
  ),
  workspace: (
    <>
      <rect x="4" y="4" width="7" height="7" rx="1.5" />
      <rect x="13" y="4" width="7" height="7" rx="1.5" />
      <rect x="4" y="13" width="7" height="7" rx="1.5" />
      <rect x="13" y="13" width="7" height="7" rx="1.5" />
    </>
  ),
};

const WEIGHT: Partial<Record<IconName, number>> = {
  close: 2.4,
  chevronDown: 2.4,
  chevronUp: 2.6,
  chevronRight: 2.4,
  chevronLeft: 2.4,
  plus: 2,
  focus: 2,
  unfocus: 2,
  clock: 2,
  pin: 2,
  pinFilled: 2,
  back: 2.2,
  forward: 2.2,
  check: 2.2,
};

export function Icon({
  name,
  size = 14,
  className,
  strokeWidth,
}: {
  name: IconName;
  size?: number;
  className?: string;
  strokeWidth?: number;
}) {
  return (
    <svg
      className={`shrink-0 ${className ?? ""}`}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={strokeWidth ?? WEIGHT[name] ?? 1.7}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {PATHS[name]}
    </svg>
  );
}
