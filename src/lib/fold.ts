/** Lowercase text with Latin combining diacritics removed, keeping Japanese, Korean, and other scripts intact. */
export function foldSearch(text: string): string {
  if (/^[\x00-\x7f]*$/.test(text)) return text.toLowerCase();
  return text.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/\u0131/g, "i").normalize("NFC");
}
