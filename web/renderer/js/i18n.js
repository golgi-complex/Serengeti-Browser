// Tiny bilingual helper: all strings are written inline as tr('Русский', 'English').
// Changing the language reloads the shell, so render-time selection is sufficient.

let currentLanguage = 'ru';

export function setLanguage(lang) {
  currentLanguage = lang === 'en' ? 'en' : 'ru';
}

export function getLanguage() {
  return currentLanguage;
}

export function tr(ru, en) {
  return currentLanguage === 'en' ? en : ru;
}

export function plural(n, one, few, many) {
  const value = Math.abs(Number(n) || 0);
  const mod10 = value % 10;
  const mod100 = value % 100;
  if (mod10 === 1 && mod100 !== 11) return one;
  if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) return few;
  return many;
}

export function countLabel(n, formsRu, formsEn) {
  if (currentLanguage === 'en') {
    const word = n === 1 ? formsEn[0] : formsEn[1];
    return `${n} ${word}`;
  }
  return `${n} ${plural(n, formsRu[0], formsRu[1], formsRu[2])}`;
}
