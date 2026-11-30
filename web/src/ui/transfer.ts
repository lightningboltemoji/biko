// Export a space as a zip; import a folder of markdown.

import { ok } from "../core/types";
import { biko } from "../state/biko";

export async function exportSpace(space: string, name: string, toast: (s: string) => void) {
  toast("Preparing export…");
  try {
    const zip = ok<Uint8Array>(await biko().op((e, op) => e.exportSpace(op, space)));
    const url = URL.createObjectURL(new Blob([zip as BlobPart], { type: "application/zip" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = `${(name || "bikō").replace(/[\\/:*?"<>|]/g, "-")}.zip`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
    toast("Exported.");
  } catch (err) {
    toast(`Export failed: ${err}`);
  }
}

/** Opens a folder picker and imports the markdown inside. */
export function importFolder(space: string, toast: (s: string) => void) {
  const input = document.createElement("input");
  input.type = "file";
  input.multiple = true;
  input.setAttribute("webkitdirectory", "");
  input.onchange = async () => {
    const files = [...(input.files ?? [])];
    if (!files.length) return;
    toast(`Importing ${files.length} files…`);
    const entries: [string, Uint8Array][] = [];
    for (const f of files) {
      const path = (f as File & { webkitRelativePath?: string }).webkitRelativePath || f.name;
      entries.push([path, new Uint8Array(await f.arrayBuffer())]);
    }
    try {
      const r = ok<{ notes: number; attachments: number }>(
        await biko().op((e, op) => e.importFiles(op, space, undefined, entries)),
      );
      toast(`Imported ${r.notes} notes and ${r.attachments} attachments.`);
    } catch (err) {
      toast(`Import failed: ${err}`);
    }
  };
  input.click();
}
