/** Parses either a 6-digit room code or a full Lintel share URL (#r= or ?r=) without scraping domain digits. */
export function parseRoomInput(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const param = /[#?&]r=(\d{6})(?!\d)/.exec(trimmed);
  if (param) return param[1]!;
  const plain = /^(\d{3})[\s-]?(\d{3})$/.exec(trimmed);
  if (plain) return `${plain[1]}${plain[2]}`;
  return null;
}

export function formatRoomCode(code: string): string {
  const clean = code.replace(/\D/g, '').slice(0, 6);
  return clean.length === 6 ? `${clean.slice(0, 3)} ${clean.slice(3)}` : clean;
}
