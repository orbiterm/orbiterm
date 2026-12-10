'use strict';
// notewindow.js mayCall: the API paths a note window's page may ask for. Every call a note window makes (web/notes.js's
// netApi in a note window) passes; a path that would read differently once a URL parser or the API has it (a "." or
// ".." segment, encoded dots or separators, an encoded "%" that a second decoding makes one, a backslash, an empty
// segment, one that doesn't decode, another host) is refused, whatever allowed path it starts with.
//   node tests/note-api-paths.selfcheck.js
const { mayCall } = require('../src/notewindow');

let failed = 0;
const check = (ok, what) => {
  if (ok) console.log(`ok   ${what}`);
  else {
    failed++;
    console.log(`FAIL ${what}`);
  }
};

const ID = '0f8fad5b-d9cb-469f-a165-70867728950e';
const MEMBER = '7c9e6679-7425-40de-944b-e07fc1f90ae7';
// web/notes.js's netApi calls, as a note window makes them.
const calls = [
  ['GET', `v1/notes/${ID}/attachments`],
  ['GET', 'v1/account'],
  ['POST', 'v1/auth/github'],
  ['POST', 'v1/auth/email'],
  ['POST', 'v1/auth/email/verify'],
  ['GET', 'v1/social'],
  ['POST', 'v1/notes'],
  ['POST', `v1/notes/${ID}/members`],
  ['GET', 'v1/notes'],
  ['DELETE', `v1/notes/${ID}/members/${MEMBER}`],
  ['DELETE', `v1/notes/${ID}`],
];
for (const [method, p] of calls) check(mayCall(p, method) === true, `allowed: ${method} ${p}`);

const refused = [
  ['GET', 'v1/notes/../account/signout'],
  ['GET', `v1/notes/${ID}/..`],
  ['GET', 'v1/notes/x/a..b'],
  ['GET', 'v1/notes/%2e%2e/account/signout'],
  ['GET', 'v1/notes/%2E%2E/account/signout'],
  ['GET', 'v1/notes/.%2e/account'],
  ['GET', 'v1/notes/x%2ey'],
  ['GET', 'v1/notes/x%2fy'],
  ['GET', 'v1/notes/x%2Fy'],
  ['GET', 'v1/notes/x%5cy'],
  ['GET', 'v1/notes/x%5Cy'],
  ['GET', 'v1/notes/%252e%252e'],
  ['GET', 'v1/notes/%252E%252E/account/signout'],
  ['GET', 'v1/notes/x%252fy'],
  ['GET', 'v1/notes/x%255Cy'],
  ['GET', 'v1/notes/x%25y'],
  ['GET', 'v1/notes\\..\\account\\signout'],
  ['GET', 'v1/notes/x\\y'],
  ['GET', 'v1/notes/x?y\\z'],
  ['GET', 'v1/notes/./x'],
  ['GET', 'v1/notes/x/.'],
  ['GET', 'v1/notes//x'],
  ['GET', 'v1//notes'],
  ['GET', 'v1/notes/'],
  ['GET', 'v1/no\ttes/x'],
  ['GET', 'v1/notes/x\n'],
  ['GET', ' v1/notes/x'],
  ['GET', '/v1/notes'],
  ['GET', '//api.example.test/v1/notes'],
  ['GET', 'https://api.example.test/v1/notes'],
  ['GET', 'v1/notes/%zz'],
  ['GET', 'v1/notes/%e0%a4%a'],
  ['GET', 'v1/notes#x'],
  ['GET', 'v1/notes/x?y#z'],
  ['GET', 'v1/notes;x'],
  ['GET', 'v1/notes/x;y'],
  ['POST', 'v1/account'],
  ['GET', 'v1/account/signout'],
  ['POST', 'v1/auth/other'],
  ['GET', 'v1/auth/github'],
  ['GET', 'v1/friends'],
  ['GET', 'V1/notes'],
];
for (const [method, p] of refused) check(mayCall(p, method) === false, `refused: ${method} ${JSON.stringify(p)}`);

console.log(failed ? `${failed} failed` : 'all ok');
process.exit(failed ? 1 : 0);
