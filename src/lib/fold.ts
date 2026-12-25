/** Lowercase text with Latin combining diacritics removed, keeping Japanese, Korean, and other scripts intact. */
export function foldSearch(text: string): string {
  return text.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").normalize("NFC");
}
