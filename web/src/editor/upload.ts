/** An image's natural size, read by the browser. */
export async function imageSize(f: Blob): Promise<[number, number] | null> {
  try {
    const bmp = await createImageBitmap(f);
    const size: [number, number] = [bmp.width, bmp.height];
    bmp.close();
    return size;
  } catch {
    return null;
  }
}
