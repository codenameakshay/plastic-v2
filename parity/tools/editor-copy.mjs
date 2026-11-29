import { APP_NAME } from "../../tools/format-ids.mjs";

const genericCopy = new RegExp(`^(?:anything else\\??|are you sure\\??|back|cancel|cancelling…|${APP_NAME}|close|continue|discarding|dismiss|done|for example[, :].*|got it|instead|later|loading(?:…)?|looking…|more|no|ok|other|starting|skip(?: for now)?|try again|use|yes)$`, "i");

export const isGenericCopy = (label) => genericCopy.test(label);
