import { isGermanCompany } from '@/lib/books';
import type { SupportedLanguage } from '@/lib/language';

/** The German texts are written the Swiss way; a company in Germany reads "ß" and "USt.". */
const WORDS: [RegExp, string][] = [
  [/MWST-/g, 'USt-'], [/MwSt-/g, 'USt-'], [/MWST|MwSt\.?/g, 'USt.'], [/Mehrwertsteuer/g, 'Umsatzsteuer'],
  [/Strasse/g, 'Straße'], [/strasse/g, 'straße'], [/chliess/g, 'chließ'], [/ausser/g, 'außer'], [/Ausser/g, 'Außer'],
  [/\bgross/g, 'groß'], [/\bGross/g, 'Groß'], [/Grösse/g, 'Größe'], [/gemäss/g, 'gemäß'], [/Gemäss/g, 'Gemäß'],
  [/Massnahme/g, 'Maßnahme'], [/\bGruss/g, 'Gruß'],
  [/\bheisst/g, 'heißt'], [/\bweiss\b/g, 'weiß'], [/Fuss/g, 'Fuß'],
];

export function germanWording(text: string, language: SupportedLanguage): string {
  if (language !== 'de' || !isGermanCompany()) return text;
  return WORDS.reduce((result, [from, to]) => result.replace(from, to), text);
}
