/** Finding an account by a part of its number or of its name. */
export interface SearchableAccount {
  id: string;
  number: number;
  name: string;
}

/** Lower case without accents: "Gebäude" is found by "gebaude", "Créanciers" by "crean". */
export function fold(text: string): string {
  return text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replace(/ß/g, 'ss');
}

/** Lower is better, null is no match. */
function score(number: string, name: string, query: string, words: string[]): number | null {
  if (number === query) return 0;
  if (number.startsWith(query)) return 1;
  if (name.startsWith(query)) return 2;
  if (name.split(/[^\p{L}\p{N}]+/u).some((word) => word.startsWith(query))) return 3;
  if (name.includes(query)) return 4;
  if (number.includes(query)) return 5;
  const both = `${number} ${name}`;
  return words.every((word) => both.includes(word)) ? 6 : null;
}

/** The matching accounts, best first, by number within equal matches. */
export function searchAccounts<T extends SearchableAccount>(
  accounts: T[],
  search: string,
  shownNumber: (number: number) => string = String,
): T[] {
  const query = fold(search).trim().replace(/\s+/g, ' ');
  const words = query.split(' ');
  const found: { account: T; rank: number }[] = [];
  for (const account of accounts) {
    const rank = query
      ? score(shownNumber(account.number), fold(account.name), query, words)
      : 0;
    if (rank !== null) found.push({ account, rank });
  }
  return found
    .sort((a, b) => a.rank - b.rank || a.account.number - b.account.number)
    .map((f) => f.account);
}
