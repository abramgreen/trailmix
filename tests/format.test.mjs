import assert from "node:assert/strict";
import test from "node:test";
import {
  allBackLabel,
  countLabel,
  failedCardNotice,
  gettingReadyLabel,
  mediaPhrase,
  nounFor,
  pendingSaveNotice,
  problemInfoFor,
  remainingOnCardNotice,
  saveBatchSummary,
  savedHeading,
  unsavedEraseWarning,
} from "../src/lib/format.ts";

const v = { kind: "video" };
const p = { kind: "photo" };

test("mediaPhrase and countLabel handle singular, plural, photos, and mixed media", () => {
  assert.equal(mediaPhrase([v]), "1 video");
  assert.equal(mediaPhrase([v, v]), "2 videos");
  assert.equal(mediaPhrase([p]), "1 photo");
  assert.equal(mediaPhrase([p, p, p]), "3 photos");
  assert.equal(mediaPhrase([v, p]), "1 video and 1 photo");
  assert.equal(mediaPhrase([v, v, p]), "2 videos and 1 photo");

  assert.equal(countLabel([p]), "1 photo");
  assert.equal(countLabel([v, p, p]), "1 video, 2 photos");
});

test("nounFor, allBackLabel, savedHeading, and gettingReadyLabel adapt to media kinds", () => {
  assert.equal(nounFor([v]), "Video");
  assert.equal(nounFor([v, v]), "Videos");
  assert.equal(nounFor([p]), "Photo");
  assert.equal(nounFor([p, p]), "Photos");
  assert.equal(nounFor([v, p]), "Files");

  assert.equal(allBackLabel([v, v]), "All Videos");
  assert.equal(allBackLabel([p, p]), "All Photos");
  assert.equal(allBackLabel([v, p]), "All Files");

  assert.equal(savedHeading([]), "Saved Videos");
  assert.equal(savedHeading([v]), "Saved Videos");
  assert.equal(savedHeading([p]), "Saved Photos");
  assert.equal(savedHeading([v, p]), "Saved Photos & Videos");

  assert.equal(gettingReadyLabel([v]), "Getting video ready…");
  assert.equal(gettingReadyLabel([v, v]), "Getting videos ready…");
  assert.equal(gettingReadyLabel([p]), "Getting photo ready…");
  assert.equal(gettingReadyLabel([p, p]), "Getting photos ready…");
  assert.equal(gettingReadyLabel([v, p]), "Getting photos and videos ready…");
});

test("failedCardNotice gives accurate counts and reassurance only when still on card", () => {
  assert.equal(
    failedCardNotice([v, v], true),
    "2 videos couldn’t be opened. They’re still on your card.",
  );
  assert.equal(
    failedCardNotice([v], true),
    "1 video couldn’t be opened. It’s still on your card.",
  );
  assert.equal(
    failedCardNotice([p], true),
    "1 photo couldn’t be opened. It’s still on your card.",
  );
  assert.equal(
    failedCardNotice([v, p], true),
    "1 video and 1 photo couldn’t be opened. They’re still on your card.",
  );
  assert.equal(failedCardNotice([v, v], false), "2 videos couldn’t be opened.");
});

test("erase warnings, pending saves, and partial erase notices use proper grammar", () => {
  assert.deepEqual(unsavedEraseWarning([v]), {
    lead: "1 video isn’t saved.",
    tail: "It’ll be gone for good.",
  });
  assert.deepEqual(unsavedEraseWarning([p, p]), {
    lead: "2 photos aren’t saved.",
    tail: "They’ll be gone for good.",
  });
  assert.deepEqual(unsavedEraseWarning([v, p]), {
    lead: "1 video and 1 photo aren’t saved.",
    tail: "They’ll be gone for good.",
  });

  assert.equal(pendingSaveNotice([]), "Saving is still in progress.");
  assert.equal(pendingSaveNotice([p]), "1 photo is still being saved.");
  assert.equal(pendingSaveNotice([v, p]), "1 video and 1 photo are still being saved.");

  assert.equal(remainingOnCardNotice([v]), "1 video is still on the card.");
  assert.equal(remainingOnCardNotice([p, p]), "2 photos are still on the card.");
  assert.equal(remainingOnCardNotice([]), "Some files are still on the card.");
});

test("problemInfoFor uses photo or video wording accurately", () => {
  assert.equal(problemInfoFor("damaged", "photo").title, "This Photo Is Damaged");
  assert.equal(problemInfoFor("empty", "photo").title, "This Photo Is Empty");
  assert.equal(problemInfoFor("failed", "photo").title, "Couldn't Open This Photo");
  assert.equal(problemInfoFor("damaged", "video").title, "This Video Is Damaged");
});

test("saveBatchSummary settles cleanly for all-saved, mixed, and all-failed batches", () => {
  assert.deepEqual(saveBatchSummary([v, p], [], true), {
    message: "Saved 1 video and 1 photo",
    showSavedAction: true,
  });
  assert.deepEqual(saveBatchSummary([v, v], [v], true), {
    message: "Saved 2 videos. 1 video couldn’t be opened. It’s still on your card.",
    showSavedAction: true,
  });
  assert.deepEqual(saveBatchSummary([], [p, p], true), {
    message: "2 photos couldn’t be opened. They’re still on your card.",
    tone: "error",
    showSavedAction: false,
  });
  assert.equal(saveBatchSummary([], [], true), null);
});
