import { Biko } from "../core/biko";

let instance: Biko | null = null;

export function biko(): Biko {
  if (!instance) throw new Error("bikō hasn't started");
  return instance;
}

export async function startBiko(): Promise<Biko> {
  instance ??= await Biko.create();
  if (import.meta.env.DEV) (window as unknown as { __biko: Biko }).__biko = instance;
  return instance;
}
