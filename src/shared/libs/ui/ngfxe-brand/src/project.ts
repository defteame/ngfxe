// SPDX-License-Identifier: MPL-2.0
// Where the project lives: its repository, the desktop app's download and the releases' page, as the landing, the app
// (top bar, Credits, the Source command) and the firmware studio link to them; the vote for the next phone and the
// roadmap; other people's projects (the DCT-3 emulator today), which the landing points to and the app's *Try other
// projects* lists; and the project's author, as the landing credits them.

/** The project's repository. */
export const REPOSITORY = "https://github.com/defteame/ngfxe";

/** A piece of a credit's words: their text, and the address they link to where they are a link. */
export interface CreditPiece {
  readonly text: string;
  readonly href?: string;
}

/** Who contributed a phone or a part of ngfxe, as the README credits them: the line's words, its links in Markdown.
 *  The app's *Credits and notices* lists them (`creditPieces`); a test holds the README's lines and these the same. */
export interface Contributor {
  readonly words: string;
}

/** The contributors, in the README's order, each its line there word for word. */
export const CONTRIBUTORS: readonly Contributor[] = [
  {
    words:
      "Nokia 8310 support was contributed by djr-747 ([pull request #110](https://github.com/defteame/ngfxe/pull/110)).", // not-a-model-name: a credit
  },
];

/** A credit's words as pieces: each Markdown link (`[words](address)`) its words and address, the text between as it
 *  is. */
export function creditPieces(words: string): CreditPiece[] {
  const out: CreditPiece[] = [];
  let at = 0;
  for (const m of words.matchAll(/\[([^\]]+)\]\(([^)\s]+)\)/g)) {
    if (m.index > at) out.push({ text: words.slice(at, m.index) });
    out.push({ text: m[1] ?? "", href: m[2] ?? "" });
    at = m.index + m[0].length;
  }
  if (at < words.length) out.push({ text: words.slice(at) });
  return out;
}

/** The project's author, as the landing credits them. */
export const AUTHOR = "defteame";

/** Their profile on the repository's host, where the landing's credit links. */
export const AUTHOR_PROFILE = "https://github.com/defteame";

/** Its host's name, as a link names it. */
export const REPOSITORY_HOST = "GitHub";

/** The desktop app for Windows (x64), portable (a zip, nothing to install), as each release names it. */
export const WINDOWS_PORTABLE = "ngfxe-windows-x64-portable.zip";

/** The newest release's desktop app, a direct download (GitHub's `releases/latest` always names the newest). */
export const DESKTOP_DOWNLOAD = `${REPOSITORY}/releases/latest/download/${WINDOWS_PORTABLE}`;

/** The Android app, as its releases name it. */
export const ANDROID_APK = "ngfxe-android.apk";

/** The Android app's download. It has releases of its own beside the desktop's, which `releases/latest` never names, so
 *  its tag stands here and is raised with each of them. */
export const ANDROID_DOWNLOAD = `${REPOSITORY}/releases/download/android-v0.5.0/${ANDROID_APK}`;

/** The newest release's page: every file it carries (the landing's *All downloads on GitHub*). */
export const RELEASES = `${REPOSITORY}/releases/latest`;

/** The vote for the next phone to bring up, on StrawPoll: the landing's *Vote*, the app's *Vote for the next phone*
 *  (Help, and Home's card) open it in a new tab, the desktop app in the system's browser. */
export const PHONE_VOTE = "https://strawpoll.com/r/ow8f868A";

/** The roadmap, a project board on GitHub: beside the vote wherever it is linked (the landing's *Roadmap*, the app's
 *  Help and Home's card). */
export const ROADMAP_URL = "https://github.com/users/defteame/projects/2";

/** The DCT-3 emulator, retro-phone, for Nokia's DCT-3 phones, which ngfxe does not run: the landing's *Also try* line
 *  links to it and the app's *Try other projects* lists it (`OTHER_EMULATORS`), a new tab in a browser, the system's
 *  browser from the desktop app. */
export const DCT3_EMULATOR = "https://retro-phone.com/";

/** Its host's name, as a link says where it goes. */
export const DCT3_HOST = "retro-phone.com";

/** Its author, as the landing and the app's card of it credit them. */
export const DCT3_AUTHOR = "djr-747";

/** Its source, where the landing's credit and the app's card of it link. */
export const DCT3_SOURCE = "https://github.com/djr-747/nokia-dct3-emulator";

/** Another emulator, as the app's *Try other projects* lists it, a card each: its name, what it runs (a line), its
 *  author, its site and its source, each with its host's name, as a link says where it goes. */
export interface OtherEmulator {
  readonly name: string;
  readonly runs: string;
  readonly author: string;
  readonly site: string;
  readonly siteHost: string;
  readonly source: string;
  readonly sourceHost: string;
}

/** The projects the app's *Try other projects* lists, in its order: the DCT-3 emulator today; another is one more
 *  item. */
export const OTHER_EMULATORS: readonly OtherEmulator[] = [
  {
    name: "DCT-3 emulator",
    runs: "Nokia's DCT-3 phones, in your browser",
    author: DCT3_AUTHOR,
    site: DCT3_EMULATOR,
    siteHost: DCT3_HOST,
    source: DCT3_SOURCE,
    sourceHost: "GitHub",
  },
];
