// SPDX-License-Identifier: MIT
// The game the converter makes builds of, as the page, the worker and the player name it. The id is
// the converter's (games/asterix/game.toml) and the directory the browser stores the game in.
// `languages` are the releases archived on archive.org (abandonware), each at a fixed URL: the page
// downloads the medium and checks it before converting it. They must match the manifest (a test in
// rc-manifest checks every medium's size and SHA-256). The page fetches them through archive.org's
// /cors/ path, which sends CORS headers (/download/ does not) but ignores Range: files come whole,
// so they are streamed, never held in memory. A file inside an archive on archive.org is served on
// its own (`<item>/<archive>/<member>`, the "view contents" link), so nothing is unpacked here.
// `parts` are the further parts of a medium split into files (`.002`, …): downloaded after it
// and joined to it.
const IA = 'https://archive.org/cors/';

export const GAMES = {
  asterix: {
    id: 'asterix',
    name: 'Astérix & Obélix',
    full: 'Astérix & Obélix (Infogrames, 2001)',
    stem: 'Asterix',
    size: 'about 60 MiB',
    web: 'asterix',
    icon: 'asterix.svg',
    // One CD for every language: the game asks for the language when it starts (the browser's is
    // preselected).
    languages: [
      { code: 'multi', flag: 'eu', label: 'English, Français, Deutsch, Español, Italiano, Português',
        title: 'Astérix & Obélix', file: 'Asterix.iso',
        url: `${IA}asterix_202012/Asterix%26OBELIX%202001/CD%20Image/Asterix.iso`, size: 61483008,
        sha256: '33892b34407bb6607cf55d6f2b78c02526a870fa157799d266e25d3c9b52aacb' },
    ],
  },
};

/* The game's icon on the page: the tab's and every img.game-icon. */
export function showIcon(game) {
  for (const l of document.querySelectorAll('link[rel=icon]')) l.href = game.icon;
  for (const i of document.querySelectorAll('img.game-icon')) i.src = game.icon;
}

/* The game a page is for (?game=<id>); there is one. */
export function gameOf(location) {
  const p = new URLSearchParams(location.search).get('game');
  return GAMES[p] || GAMES.asterix;
}
