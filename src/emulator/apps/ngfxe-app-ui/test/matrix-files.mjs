// SPDX-License-Identifier: MPL-2.0
// The shot matrix's states of a phone's own files (`./matrix.mjs`): the browser beside a running phone and over Home,
// its previews and its saves, its contacts, messages, calendar and calls, and *Export all content…*, on the demo phone's
// made-up files (`src/core/mockFiles.ts`) and personal data (`src/core/mockPersonal.ts`).

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";

/** The section's, or the window's, list of kinds read. */
const KINDS = '[data-files="kinds"] [data-files-kind="all"]';
const READ = '[data-files-read="ready"]';

/** The thumbnails in view drawn, and a preview's picture where one is open. */
async function drawn(d) {
  await until(
    () =>
      d.ctx.page.eval(`(() => {
        const box = document.querySelector("[data-menu-scroll], [data-files-dialog] [data-slot=dialog-body]");
        const at = box?.getBoundingClientRect();
        const late = [...document.querySelectorAll('li[data-file] [data-slot="thumb"]')].filter((t) => {
          const r = t.getBoundingClientRect();
          return at && r.bottom > at.top && r.top < at.bottom && !t.hasAttribute("data-picture") && /\\.(jpe?g|png|gif|bmp)$/i.test(t.closest("li").getAttribute("aria-label"));
        });
        return (late.length === 0 && !document.querySelector('[data-slot="preview"] [role="status"]')) || null;
      })()`),
    10000,
    "the pictures drawn",
  );
  await sleep(200);
}

const kind = async (d, id) => {
  await d.wait(KINDS, 10000);
  await d.wait(READ, 10000);
  await d.press(`[data-files-kind="${id}"]`);
  await d.wait(READ, 5000);
  await drawn(d);
};
const back = async (d) => {
  await d.press("[data-files-back]");
  await sleep(200);
};
const row = (name) => `li[data-file][aria-label="${name}"]`;
const openFile = async (d, name) => {
  await d.reveal(row(name));
  await d.press(`${row(name)} [data-row]`);
  await d.wait("[data-file-preview]", 5000);
  await drawn(d);
};
/** The menu with the list's order and filters, open. */
const viewMenu = async (d) => {
  await d.press("[data-view-menu]");
  await d.wait('[role="menuitemradio"], [role="menuitemcheckbox"], [role="menu"]', 5000);
  await sleep(300);
};
/** What came with the phone shown or left out: by the switch under the kinds, else in a list's menu. */
const prebuilt = async (d) => {
  if (await d.ctx.page.eval(`document.querySelector('[data-show-prebuilt] [role="switch"]') !== null`))
    await d.press('[data-show-prebuilt] [role="switch"]');
  else {
    await viewMenu(d);
    await d.press("[data-show-prebuilt]");
  }
  await sleep(300);
  await drawn(d);
};
/** The list scrolled to its end. */
const toEnd = async (d) => {
  await d.ctx.page.eval(`(() => {
    const b = document.querySelector("[data-menu-scroll], [data-files-dialog] [data-slot=dialog-body]");
    if (b) b.scrollTop = b.scrollHeight;
    return true;
  })()`);
  await sleep(300);
  await drawn(d);
};

/** The screens, given the matrix's own ways to a running phone (`start`) and to a section of its menu (`section`). */
export function filesScreens({ start, section }) {
  // with an install queue, as every phone that runs has one (`queue=1`)
  const beside = async (d, query = {}) => {
    await d.go({ queue: "1", ...query });
    await start(d, "Everyday phone");
    await section(d, "files");
  };
  return {
    // beside a running phone: the kinds, a kind with its filter, its choice and its names, folders, the previews
    async "phone-files"(d) {
      await beside(d);
      await d.state("files-kinds", async () => {
        await d.wait(READ, 10000);
        await d.shot("files-kinds");
      });
      // the filter of what came with the phone: every figure follows it
      await d.state("files-kinds-own", async () => {
        await prebuilt(d);
        await d.shot("files-kinds-own");
        await prebuilt(d);
      });
      await d.state("files-photos", async () => {
        await kind(d, "photos");
        await d.shot("files-photos");
      });
      await d.state("files-names", async () => {
        await toEnd(d);
        await d.shot("files-names");
      });
      await d.state("files-chosen", async () => {
        for (const n of ["Image012.jpg", "Image011.jpg", "Image010.jpg"]) {
          await d.reveal(row(n));
          await d.press(`${row(n)} [data-slot="checkbox"]`);
        }
        await d.wait("[data-files-chosen='3']", 5000);
        await d.shot("files-chosen");
      });
      await d.state("files-saved", async () => {
        await d.press("[data-save-chosen]");
        await d.wait(`${row("Image012.jpg")} [data-saved]`, 10000);
        await d.shot("files-saved");
      });
      await d.state("files-delete", async () => {
        await d.press("[data-delete-chosen]");
        await d.wait("[data-delete-ask]", 5000);
        await sleep(300);
        await d.shot("files-delete");
        await d.escape();
      });
      // the order and the filters, then a search
      await d.state("files-view-menu", async () => {
        await viewMenu(d);
        await d.shot("files-view-menu");
        await d.press('[role="menuitemradio"]', "Size");
        await drawn(d);
      });
      await d.state("files-sorted", async () => {
        await d.shot("files-sorted");
        await viewMenu(d);
        await d.press('[role="menuitemradio"]', "Default");
        await drawn(d);
      });
      await d.state("files-search", async () => {
        await d.ctx.page.eval(`document.querySelector("[data-list-tools] input").focus()`);
        await d.ctx.page.send("Input.insertText", { text: "jpg 01" });
        await drawn(d);
        await d.shot("files-search");
      });
      await d.state("files-search-none", async () => {
        await d.ctx.page.send("Input.insertText", { text: "xyz" });
        await d.wait('[data-files-none="search"]', 5000);
        await d.shot("files-search-none");
        await d.press('[data-files-none="search"] button');
        await drawn(d);
      });
      await d.state("files-preview-photo", async () => {
        await openFile(d, "周末在湖边拍的照片.jpg");
        await d.shot("files-preview-photo");
        await d.escape();
        await back(d);
      });
      await d.state("files-pictures", async () => {
        await kind(d, "pictures");
        await d.shot("files-pictures");
      });
      for (const [name, state] of [
        ["Balloons.png", "files-preview-transparent"],
        ["House.bmp", "files-preview-small"],
        ["Sunrise.gif", "files-preview-gif"],
        ["Logo.wbmp", "files-preview-wbmp"],
      ])
        await d.state(state, async () => {
          await openFile(d, name);
          await d.shot(state);
          await d.escape();
        });
      // the animation stopped, as under reduced motion, and stepped on
      await d.state("files-preview-gif-step", async () => {
        await openFile(d, "Sunrise.gif");
        for (let i = 0; i < 4; i++) await d.press('button[aria-label="Next frame"]');
        await d.shot("files-preview-gif-step");
        await d.escape();
      });
      await d.state("files-sounds", async () => {
        await back(d);
        await kind(d, "sounds");
        await d.shot("files-sounds");
      });
      await d.state("files-prebuilt-off", async () => {
        await prebuilt(d);
        await d.shot("files-prebuilt-off");
        await prebuilt(d);
      });
      await d.state("files-preview-sound", async () => {
        await openFile(d, "Birds.amr");
        await d.shot("files-preview-sound");
        await d.escape();
        await back(d);
      });
      // the Java apps as apps: one opened, and the question of its delete
      await d.state("files-apps", async () => {
        await kind(d, "apps");
        await d.shot("files-apps");
      });
      await d.state("files-app", async () => {
        await openFile(d, "Harbour Rapids");
        await d.shot("files-app");
        await d.press("[data-delete-shown]");
        await d.wait("[data-delete-ask]", 5000);
        await sleep(300);
        await d.shot("files-app-delete");
        await d.escape();
        await d.escape();
        await back(d);
      });
      await d.state("files-folder", async () => {
        await d.press('[data-files-kind="all"]');
        await d.press('li[data-folder="Gallery"] [data-row]');
        await d.shot("files-folder");
      });
      await d.state("files-folder-mixed", async () => {
        await d.press('li[data-folder="Received files"] [data-row]');
        await drawn(d);
        await d.shot("files-folder-mixed");
      });
      // more than are named: how many there are of each kind
      await d.state("files-delete-many", async () => {
        await d.press('[data-files] [data-slot="checkbox"]');
        await d.press("[data-delete-chosen]");
        await d.wait("[data-delete-ask]", 5000);
        await sleep(300);
        await d.shot("files-delete-many");
        await d.escape();
      });
    },

    // the section's other states: being read, read again, refused, empty, no file system, and the words a desktop host has
    async "phone-files-states"(d) {
      for (const [query, state, open] of [
        [{ phonefiles: "reading" }, "files-reading", null],
        [{ phonefiles: "snapshot" }, "files-after-snapshot", null],
        [{ phonefiles: "failed" }, "files-failed", null],
        [{ phonefiles: "unread" }, "files-card-only", null],
        [{ phonefiles: "damaged" }, "files-damaged", null],
        [{ phonefiles: "empty" }, "files-empty", "photos"],
        [{ phonefiles: "none" }, "files-none", null],
        [{ phonefiles: "contacts" }, "files-contacts-alone", null],
        [{ phonefiles: "unknown" }, "files-unknown", "pictures"],
        [{ phonefiles: "writing" }, "files-writing", "photos"],
        [{ host: "desktop" }, "files-desktop", "apps"],
      ])
        await d.state(state, async () => {
          await beside(d, query);
          // the pane is drawn a moment after its section opens
          await d.wait("[data-files-head]", 10000);
          if (open !== null) await kind(d, open);
          await d.shot(state);
        });
      // a phone without a file system exports its lists alone, those it gives a computer
      for (const [phonefiles, state] of [
        ["none", "export-none"],
        ["contacts", "export-contacts-alone"],
      ])
        await d.state(state, async () => {
          await beside(d, { phonefiles });
          await d.wait("[data-files-head] [data-export-files]", 10000);
          await d.press("[data-files-head] [data-export-files]");
          await d.wait('[data-export-dialog][aria-busy="false"]', 10000);
          await d.shot(state);
          await d.escape();
        });
      // a kind with nothing but what came with the phone, left out
      await d.state("files-only-prebuilt", async () => {
        await beside(d, { phonefiles: "own" });
        await kind(d, "pictures");
        await prebuilt(d);
        await d.shot("files-only-prebuilt");
      });
      // a phone whose apps only its own menu deletes
      await d.state("files-app-kept", async () => {
        await beside(d, { phonefiles: "applist" });
        await kind(d, "apps");
        await openFile(d, "Chess Puzzle");
        await d.shot("files-app-kept");
        await d.escape();
      });
      await d.state("files-saving", async () => {
        await beside(d, { save: "held" });
        await kind(d, "photos");
        await d.press("[data-save-all]");
        await until(
          () =>
            d.ctx.page.eval(
              `/^Saving [89] of/.test(document.querySelector("[data-files-saving] p")?.textContent ?? "") || null`,
            ),
          10000,
          "the save half way",
        );
        await d.shot("files-saving");
      });
      await d.state("files-deleting", async () => {
        await beside(d, { save: "held" });
        await kind(d, "photos");
        for (const n of ["Image012.jpg", "Image011.jpg", "Image010.jpg"]) {
          await d.reveal(row(n));
          await d.press(`${row(n)} [data-slot="checkbox"]`);
        }
        await d.press("[data-delete-chosen]");
        await d.wait("[data-delete-ask]", 5000);
        await d.press("[data-delete-ask] button", "Delete");
        await d.wait('[data-files-saving="delete"]', 5000);
        await sleep(300);
        await d.shot("files-deleting");
      });
      await d.state("files-folder-empty", async () => {
        await beside(d);
        await d.wait(KINDS, 10000);
        await d.press('[data-files-kind="all"]');
        await d.press('li[data-folder="Gallery"] [data-row]');
        await d.press('li[data-folder="Music"] [data-row]');
        await d.shot("files-folder-empty");
      });
      await d.state("files-waiting", async () => {
        await beside(d, { phonefiles: "writing" });
        await kind(d, "photos");
        await d.press(`${row("Image013.jpg")} [data-save-file]`);
        await d.wait("[data-files-saving]", 5000);
        await d.shot("files-waiting");
      });
    },

    // the running phone's contacts, messages, calendar and calls, read as they are opened
    async "phone-personal"(d) {
      const list = async (id) => {
        await d.wait(KINDS, 10000);
        await d.press(`[data-files-kind="${id}"]`);
        await d.wait("[data-list-read]", 10000);
        await until(
          () => d.ctx.page.eval(`document.querySelector("[data-list-reading]") === null || null`),
          10000,
          "the list read",
        );
        await sleep(200);
      };
      /** The pictures of the messages in view drawn. */
      const tiles = async () => {
        await until(
          () =>
            d.ctx.page.eval(
              `[...document.querySelectorAll('[data-part] [data-slot="thumb"]')].every((t) => t.hasAttribute("data-picture")) || null`,
            ),
          10000,
          "the messages' pictures drawn",
        );
        await sleep(200);
      };
      await beside(d);
      await d.state("contacts", async () => {
        await list("contacts");
        await d.shot("contacts");
      });
      await d.state("contact-card", async () => {
        await d.press('[data-contact="1"] button');
        await d.wait("[data-contact-card]", 5000);
        await sleep(300);
        await d.shot("contact-card");
        await d.escape();
        await back(d);
      });
      await d.state("talks", async () => {
        await list("messages");
        await d.shot("talks");
      });
      await d.state("talk", async () => {
        await d.press('[data-talk="15550101"] button');
        await d.wait("[data-talk-view]", 5000);
        await tiles();
        await d.shot("talk");
      });
      await d.state("talk-start", async () => {
        await d.ctx.page.eval(`(() => {
          const b = document.querySelector("[data-menu-scroll]");
          if (b) b.scrollTop = 0;
          return true;
        })()`);
        await sleep(300);
        await d.shot("talk-start");
      });
      await d.state("talk-part", async () => {
        await d.reveal("[data-part]");
        await d.press("[data-part]");
        await d.wait("[data-file-preview]", 5000);
        await drawn(d);
        await d.shot("talk-part");
        await d.escape();
        await back(d);
      });
      await d.state("templates", async () => {
        await d.reveal("[data-templates]");
        await d.press("[data-templates]");
        await d.wait("[data-template-list]", 5000);
        await d.shot("templates");
        await back(d);
        await back(d);
      });
      await d.state("calendar", async () => {
        await list("calendar");
        await d.shot("calendar");
        await back(d);
      });
      await d.state("calls", async () => {
        await list("calls");
        await d.shot("calls");
        await back(d);
      });
      await d.state("files-kinds-read", async () => {
        await d.wait(KINDS, 5000);
        await d.shot("files-kinds-read");
      });
    },

    // a read of them under way, waiting, refused, finding nothing or not all of it
    async "phone-personal-states"(d) {
      for (const [personal, id, seen] of [
        ["held", "messages", /left$/],
        ["waiting", "contacts", /PC tool/],
        ["failed", "contacts", /answer/],
        ["empty", "calls", /yet/],
        ["new", "messages", /yet/],
        ["short", "contacts", /SIM card/],
      ])
        await d.state(`personal-${personal}`, async () => {
          // a new phone has no multimedia messages either
          await beside(d, personal === "new" ? { personal, phonefiles: "own" } : { personal });
          await d.wait(KINDS, 10000);
          await d.press(`[data-files-kind="${id}"]`);
          await until(
            () =>
              d.ctx.page.eval(
                `[...document.querySelectorAll("[data-personal] p, [data-personal] span, [data-list-reading] p, [data-files-none]")].some((e) => ${seen}.test(e.textContent)) || null`,
              ),
            15000,
            `the list ${personal}`,
          );
          await d.shot(`personal-${personal}`);
        });
      // a template of one's own among those that came with the phone
      await d.state("templates-own", async () => {
        await beside(d, { personal: "own" });
        await d.wait(KINDS, 10000);
        await d.press('[data-files-kind="messages"]');
        await d.wait("[data-templates]", 10000);
        await d.press("[data-templates]");
        await d.wait("[data-template-list]", 5000);
        await d.shot("templates-own");
      });
    },

    // *Export all content…* of a running phone: its lists among the kinds, read first, or not to be read
    async "phone-export"(d) {
      const open = async (query) => {
        await beside(d, query);
        await d.wait(READ, 10000);
        await d.press("[data-export-files]");
        await d.wait('[data-export-dialog][aria-busy="false"]', 10000);
        await sleep(300);
      };
      await d.state("export-running", async () => {
        await open({});
        await d.shot("export-running");
      });
      await d.state("export-running-done", async () => {
        await d.press("[data-export-run]");
        await d.wait("[data-export-done]", 20000);
        await sleep(400);
        await d.shot("export-running-done");
      });
      await d.state("export-reading", async () => {
        await open({ personal: "held" });
        await d.press("[data-export-run]");
        await until(
          () =>
            d.ctx.page.eval(
              `/left$/.test(document.querySelector('[data-export-read="reading"] .text-note')?.textContent ?? "") || null`,
            ),
          15000,
          "a list being read",
        );
        await d.shot("export-reading");
      });
      await d.state("export-unread", async () => {
        await open({ personal: "failed" });
        await d.press("[data-export-run]");
        await d.wait("[data-export-unread]", 10000);
        await d.shot("export-unread");
      });
      // a phone with drives: its file system as the last row, and the note under it
      const drives = { card: "songs", cardonly: "1" };
      for (const [state, query, press] of [
        ["export-drives", drives, null],
        ["export-drives-unticked", drives, '[data-export-kind="file_system"]'],
        ["export-drives-own", drives, '[data-prebuilt="on"]'],
        ["export-drives-no-card", { cardonly: "1" }, null],
      ])
        await d.state(state, async () => {
          await open(query);
          if (press !== null) await d.press(press);
          await d.ctx.page.eval(`document.querySelector("[data-not-included]").scrollIntoView({ block: "end" })`);
          await sleep(600);
          await d.shot(state);
        });
      // how such an export ends: made, with lists that could not be read, and too large for the browser
      for (const [state, query, end] of [
        ["export-drives-done", {}, "[data-export-done]"],
        ["export-drives-unread", { personal: "failed" }, "[data-export-done]"],
        ["export-drives-no-room", { save: "large" }, "[data-export-no-room]"],
      ])
        await d.state(state, async () => {
          await open({ ...drives, ...query });
          await d.press("[data-export-run]");
          await d.wait(end, 20000);
          await sleep(400);
          await d.shot(state);
        });
    },

    // a stopped phone's files in a window over Home, with its preview over it
    async "home-files"(d) {
      const menu = async (query, item, who = "Everyday phone") => {
        await d.go(query);
        await d.wait('button[data-product="AB-12"]');
        await d.press(`button[aria-label="Actions for ${who}"]`);
        if (item !== null) await d.press('[role="menuitem"]', item);
      };
      await d.state("files-home-menu", async () => {
        await menu({}, null);
        await d.shot("files-home-menu");
      });
      await d.state("files-home-kinds", async () => {
        await menu({}, "Phone content…");
        await d.wait(READ, 10000);
        await d.shot("files-home-kinds");
      });
      await d.state("files-home-photos", async () => {
        await kind(d, "photos");
        await d.shot("files-home-photos");
      });
      await d.state("files-home-preview", async () => {
        await openFile(d, "Image012.jpg");
        await d.shot("files-home-preview");
        await d.escape();
      });
      await d.state("files-home-messages", async () => {
        await back(d);
        await d.press('[data-files-kind="messages"]');
        await d.wait("[data-talk]", 5000);
        await d.shot("files-home-messages");
      });
      await d.state("files-home-tab", async () => {
        await menu({ phonefiles: "tab" }, "Phone content…");
        await d.wait(READ, 10000);
        await d.shot("files-home-tab");
      });
      await d.state("files-home-image", async () => {
        await menu({}, "Phone content…", "Demo phone");
        await d.wait(READ, 10000);
        await d.shot("files-home-image");
      });
      await d.state("files-home-card-only", async () => {
        await menu({ phonefiles: "unread" }, "Phone content…");
        await kind(d, "all");
        await d.shot("files-home-card-only");
      });
      await d.state("export-instance", async () => {
        await menu({}, "Export phone instance…");
        await d.wait("[data-export-instance]", 10000);
        await sleep(300);
        await d.shot("export-instance");
      });
      await d.state("export-instance-without", async () => {
        await d.press("[data-without-history]");
        await d.shot("export-instance-without");
        await d.escape();
      });
      await d.state("export", async () => {
        await menu({}, "Export all content…");
        await d.wait("[data-export-kind]", 10000);
        await d.shot("export");
      });
      await d.state("export-prebuilt-off", async () => {
        await d.press("[data-prebuilt]");
        await d.shot("export-prebuilt-off");
        await d.press("[data-prebuilt]");
      });
      await d.state("export-done", async () => {
        await d.press("[data-export-run]");
        await d.wait("[data-export-done]", 20000);
        await sleep(400);
        await d.shot("export-done");
      });
      for (const [query, state] of [
        [{ host: "desktop" }, "export-desktop"],
        [{ phonefiles: "unknown" }, "export-unknown"],
        [{ phonefiles: "empty" }, "export-empty"],
      ])
        await d.state(state, async () => {
          await menu(query, "Export all content…");
          await d.wait('[data-export-dialog][aria-busy="false"]', 10000);
          await d.shot(state);
        });
      await d.state("export-part", async () => {
        await menu({ save: "held" }, "Export all content…");
        await d.wait("[data-export-kind]", 10000);
        await d.press("[data-export-run]");
        await until(
          () =>
            d.ctx.page.eval(
              `/^Saving (1[5-9]|2\\d) of/.test(document.querySelector("[data-files-saving] p")?.textContent ?? "") || null`,
            ),
          10000,
          "the export half way",
        );
        await d.shot("export-part");
      });
    },
  };
}
