// Run with: node --test tests/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { searchAccounts } from '../src/lib/account-search.ts';
import { ledgerPath } from '../src/lib/ledger-link.ts';

const accounts = [
  { id: 'a', number: 1000, name: 'Kasse' },
  { id: 'b', number: 1100, name: 'Forderungen Debitoren' },
  { id: 'c', number: 2000, name: 'Créanciers' },
  { id: 'd', number: 6100, name: 'Unterhalt 1100er Geräte' },
  { id: 'e', number: 860, name: 'Gewinnvortrag' },
];
const ids = (query: string, shown?: (n: number) => string) =>
  searchAccounts(accounts, query, shown).map((a) => a.id);

test('a number prefix comes before a match in the name', () => {
  assert.deepEqual(ids('1100'), ['b', 'd']);
  assert.deepEqual(ids('1'), ['a', 'b', 'd']);
});

test('parts of names are found without accents and in any case', () => {
  assert.deepEqual(ids('creanc'), ['c']);
  assert.deepEqual(ids('GERATE'), ['d']);
  assert.deepEqual(ids('bitor'), ['b']);
});

test('several words and the padded German number', () => {
  assert.deepEqual(ids('debi ford'), ['b']);
  assert.deepEqual(ids('086', (n) => String(n).padStart(4, '0')), ['e']);
});

test('nothing typed lists all by number, nonsense none', () => {
  assert.deepEqual(ids('  '), ['e', 'a', 'b', 'c', 'd']);
  assert.deepEqual(ids('zzz'), []);
});

test('the ledger address names the account and the period', () => {
  assert.equal(ledgerPath('x y'), '/reports/account-ledger?account_id=x+y&from=');
  assert.equal(
    ledgerPath('a', { from: '2027-01-01', to: '2027-12-31' }),
    '/reports/account-ledger?account_id=a&from=2027-01-01&to=2027-12-31',
  );
});
