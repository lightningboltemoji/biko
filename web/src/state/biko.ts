import { Biko } from "../core/biko";

let instance: Biko | null = null;

/** The page's engine host. Throws before `startBiko` finishes. */
export function biko(): Biko {
  if (!instance) throw new Error("bikō hasn't started");
  return instance;
}

export async function startBiko(): Promise<Biko> {
  instance ??= await Biko.create();
  // Dev builds expose the host for debugging and tests.
  if (import.meta.env.DEV) (window as unknown as { __biko: Biko }).__biko = instance;
  return instance;
}
