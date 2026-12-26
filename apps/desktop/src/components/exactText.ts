/** For inputs whose text must stay exactly as typed. macOS otherwise turns `cat` into `Cat`, which matches no rule. */
export const EXACT_TEXT = { autoCapitalize: "none", autoCorrect: "off", spellCheck: false } as const;
