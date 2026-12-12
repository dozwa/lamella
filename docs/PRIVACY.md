# Lamella privacy statement

Version of 12 December 2026. The German version (`DATENSCHUTZ.md`) is the
authoritative one.

## Who is responsible

Dorian Zwanzig\
c/o Eberswalde University for Sustainable Development (HNEE)\
Schicklerstraße 5, 16225 Eberswalde, Germany

Contact for questions and access requests: dorianzwanzig@gmail.com

## In short

Lamella has no server and no account. Reviews, decisions, full texts and your key stay on your computer.
The maker receives something from the app only if you agree, and separately for each of three parts: a sign
of use at every start, the figures of a session, and which functions are used (see “Usage figures”). Without
your consent he receives nothing: no usage figures, no crash reports. Otherwise the app
on its own only checks for updates (can be switched off, see below); every other request happens only when
you start the function yourself or have set up a service for it.

## What is kept on your computer

- **Reviews:** one file per review in the app's data folder. It holds the bibliographic records, every
  decision as a signed event and the members' names.
- **Your key:** in the macOS Keychain, under “open-review-tool”. The app signs your decisions with it. The
  API key of an AI is kept there too.
- **Settings** and, if you load them, the indexes of the thesauri.
- **Technical log** (`diagnostics.log`), while it is switched on (Settings, “About Lamella”): which commands
  and pages were used, how long they took and which error message came. Paths, file names, addresses,
  everything in quotation marks and everything that looks like a key are taken out before anything is
  written; titles, abstracts, decisions and names never go in. It stays on your computer until you delete it
  or attach it yourself.
- **Full texts** stay where you put them: in your folder or in Zotero. The app reads them and never changes
  them. Full texts the lead sends you as a file are put into the app's data folder (`erhalten`); they can be
  deleted again in the “Full texts” tab. File paths from a reference manager's export are remembered in the
  review on this computer; they are not passed on to your team. A linked library (EndNote, Citavi,
  JabRef) is only read on your computer and never changed; where it lies stays on your computer. When the
  lead links such a library, the program, the library's file name and, for each assigned full text, its path
  inside the library are written to the log and so reach the team. A Citavi archive is unpacked
  into the app's data folder (`bibliothek`) until you remove the link.

The app is not a backup. Whoever has your computer or your backup has these files.

## What you pass on yourself

Teams work together through files that you send yourself or put into a shared folder.

- **Identity file:** your name and your public key.
- **Packages and returns:** records, events and the members' names. While a stage is blind, a package holds
  only the votes of the person who receives it. Each of these files is encrypted for exactly one person; as
  in the shared folder only ids stay readable, no names and no content.
- **Shared folder:** every file there is encrypted for exactly one person. The id of the review and the
  pseudonymous ids of sender and recipient stay readable. Whoever runs the folder (a university, a cloud
  provider) sees that files are exchanged, and when.
- **Full texts (`.ortfiles`):** only if the lead creates such a file: the PDFs with the record's identifier and
  their checksum, encrypted for the people chosen. Readable are the identifiers of review and file, the number
  of PDFs and the pseudonymous identifiers of sender and recipients. Whether you may pass full texts on within
  the team depends on their licence.
- **Reproduction package:** meant for publication. It holds every event with pseudonymous ids, but no names
  and no abstracts. Someone who knows who was on the team may be able to link ids to people: that person's
  decisions can then be read. Settle this in the team before you publish a package.

- **Bug report with log:** if you tick it in “Report a bug”, the last 30 minutes of the technical log are in
  the text of the email or the issue (issues on GitHub are public). You see it first and send it yourself.

You and your team are responsible for what your team exchanges and publishes.

## Requests to other services

Each of these requests goes straight from your computer to the service named. As with any request, the
service sees your internet address. The maker of Lamella takes no part and learns nothing of it.

| Function | When | What is sent | To whom |
|---|---|---|---|
| AI suggestion in screening | when you ask for a suggestion | title and questions of the review, criteria, terms from the glossary, title and abstract of the record, further publication details on request; your API key | the service whose address you entered |
| AI suggestion for extraction | when you ask for a suggestion | as above, plus the fields of the form and the text of the full text | the same service |
| Rating by the AI for the relevance ranking “AI prior knowledge” (lead only) | when you choose “Have them rated” on a stage's page | as for the AI suggestion in screening, for every record of the stage; your API key | the same service |
| Embeddings for the relevance ranking “semantic” | when you choose “Compute” on a stage's page | title and abstract of every record of the stage, the name of the model; your API key | the same service |
| Check for retractions and corrections | when the lead starts the check | the DOIs of the records checked | Crossref (`api.crossref.org`) |
| Reading in a registration | when the lead reads a registration from OSF | the id of the registration | OSF, Center for Open Science (`api.osf.io`) |
| Timestamps | if a service is entered: on registering, on closing a stage, before a reproduction package, on opening the “Audit trail” area (when a stamp is due) and on request | a hash of the state of the log, nothing else | the timestamping service whose address you entered |
| Loading a thesaurus | when you load MeSH or AGROVOC | nothing but the request for the file | U.S. National Library of Medicine (`nlmpubs.nlm.nih.gov`) or FAO (`agrovoc.fao.org`) |
| Check for updates | at every start of the released app while “Check for updates at start” is switched on, and on request | nothing but the request for a file; no version, no identifier, nothing about your reviews | GitHub (`raw.githubusercontent.com`) |
| Installing an update | when you choose “Install and restart” in the dialog | nothing but the request for the file of the new version | GitHub (`github.com` and the servers GitHub delivers files from) |
| Sign of use at start | at every start of the released app, only with your consent | number of the installation, version of the app, kind of system (see “Usage figures”), encrypted | the maker's service (`usage-lamella.dorianzwanzig.de`) |
| Figures of a session | when the released app closes, only with your separate consent | duration, number of AI requests by kind of provider and model, number of reviews opened and of decisions taken (see “Usage figures”), encrypted | the same service |
| Functions used | when the released app closes, only with your separate consent | how often each function of a fixed list was used (see “Usage figures”), encrypted | the same service |
| Zotero | when you match full texts from Zotero | requests to Zotero on your own computer (`127.0.0.1`) | nobody outside your computer |

With an AI on your own computer (such as Ollama or LM Studio) nothing leaves your computer here either. The
lead can switch AI suggestions off for a whole review.

The requests to Crossref, OSF, the timestamping service, the thesauri, the check for updates and the usage figures name only “open-review-tool” as
their sender, no name and no email address.

**Full texts and AI:** for extraction the text of a full text goes to the AI service. Check that the full
text's licence and your agreement with the provider allow that.

## Pages the app opens in the browser

“Report a bug”, “User guide”, “Privacy statement”, “Terms of use”, “Star on GitHub” and “Buy a coffee” open
a page in your browser or a draft in your mail program. The app sends nothing in doing so. What you submit
there goes to GitHub (GitHub, Inc., USA), to Buy Me a Coffee (USA) or as an
email to the maker, under those services' terms.

A bug report contains what you write into the dialog, the versions of the app and of the operating system,
and the page of the app you were on, without the ids of reviews; if you tick it, also the last 30 minutes of
the technical log (see “What is kept on your computer”). You see the whole text before you send it. An issue
on GitHub is public.

On every tenth start the app asks on the overview whether you would like to support its development. It
keeps the counter for this in a file on your computer; it is never sent.

## Usage figures (only with your consent)

Lamella is free. So that the maker can see whether and how much the app is used, and which of its functions,
it asks once whether it may send figures: separately for each of the three parts below, nothing is ticked in
advance, and a no changes nothing about what the app can do. Whoever was asked when there were fewer parts is
asked once more, with their earlier answers as they gave them. As long as this statement still lacks details
(in double square brackets), the app does not ask and sends nothing; a development version never sends.

Every message carries a random number made on your computer when you first agreed (the number of the
installation). It is not derived from your name, your computer or anything else about you. With it go the
version of the app and the kind of system, such as “macos aarch64” or “windows x86_64”, without a version and
without the computer's name.

### 1. Sign of use at start

Once at every start: only the number of the installation, the version and the kind of system.

### 2. Figures of a session (separate consent)

Once when the app closes; if that fails, at the next start:

- how long the app was open, in minutes;
- how many requests went to an AI, by kind of provider (such as “openai”, “anthropic”, “local” for an AI on
  your computer, “other” for any other) and name of the model. The provider's address is not sent;
- how many different reviews were opened;
- how many decisions were taken (votes and consensus decisions), as a number.

### 3. Which functions are used (separate consent)

Once when the app closes; if that fails, at the next start: how often each function was used while the app
was open, that is which areas of a review and which pages were shown (such as “Criteria” or screening),
whether focus mode was switched on, and how often commands such as importing, voting, closing a stage,
exporting or an AI suggestion were called.

A function is named by the name the app gives it (for example `tab:criteria`, `look:focus`, `did:voteCast`).
The names are a fixed list built into the app; what is not on it is not counted, and no name holds anything of
yours. Not sent is when a function was used, in which order, in which review or with what content.

### What is never sent

Names, email addresses, titles, abstracts, criteria, notes, single decisions, full texts, file names, paths,
identifiers of reviews, the address of your AI provider, API keys, the name of your computer.

The settings show the messages exactly as they would be sent under “About Lamella” (“Show what would be
sent”). Consents, the number and figures still waiting to be sent are kept in the file `usage.json` in the
app's data folder; they never go into a review or a package. Counting happens only while the app is open, and
only in memory.

**Encrypted on the way:** the app encrypts the message with a public key of the maker before it leaves your
computer (a sealed box as in libsodium). A service that receives the connection in front of the server and
passes it on cannot read it; it is opened on the maker's server, checked there and stored. The encryption
does not hide that a message was sent, when, or from which internet address.

The maker's service stores with each message only the message itself and the day it came. The internet
address it came from reaches the service as with any request; the service does not store it and writes it to
no log. A random number still lets an installation be recognised again: the details are therefore
pseudonymous, not anonymous.

On its way to the server every message passes through the network of Cloudflare (Cloudflare, Inc., 101
Townsend St., San Francisco, CA 94107, USA), which protects the server from attacks and makes it reachable
from the internet. As with every request, Cloudflare sees the internet address the message comes from, the
time and technical details of the connection, but not what the message says: that is encrypted for the
maker's server. Cloudflare processes these details on the maker's behalf (as a processor under Art. 28 GDPR,
Cloudflare's Data Processing Addendum), by its own account in data centres in the USA and in Europe and for a
limited time; Cloudflare names no fixed period for it. The transfer to the USA rests on the EU Commission's
adequacy decision for the EU-US Data Privacy Framework, under which Cloudflare is certified. The maker does
not fetch these details from Cloudflare and does not join them with the usage figures. Hetzner Online GmbH, at
which the server stands, logs nothing about a message.

The usage figures are stored on a server of Hetzner Online GmbH in Germany for 365 days and deleted after
that. Encrypted backup copies on the same server hold them for up to 14 days longer; then they are deleted
there too. They serve only the development of Lamella and are passed on to nobody but those named here.

**Switching it off:** in the settings under “About Lamella”, with one switch for each of the three parts. From
then on the app no longer sends that part, and figures of that part still waiting are deleted. Once none of
the three is on, the number of the installation is deleted from your computer too; if you agree again later, a
new one is made.

## Legal basis

The app sends usage figures only with your consent, separately for each of the three parts (Art. 6(1)(a)
GDPR; for storing and reading the number of the installation and the figures on your computer § 25(1)
TDDDG). You can withdraw each consent at any time; what was sent
until then is not affected. Otherwise the maker receives no personal data through the app. If you write him an email or an issue, he
processes what you wrote in order to answer and to fix the problem (Art. 6(1)(f) GDPR); emails are deleted
once the matter is settled. Requests to other services fall under those services' privacy statements and,
where there is one, your agreement with the service.

## Your rights

Where the maker holds data of yours (usage figures, an email, an issue), you have the right of access,
rectification, erasure, restriction, data portability, objection, and to lodge a complaint with a data
protection authority. To have usage figures deleted, name the number of the installation; the settings show it
as long as your consent stands. They are then deleted from the database at once and are gone from the backup
copies after 14 days at the latest.

## Changes

A newer version of the app may bring a newer statement. If it changes in what it says, the app asks again at
the next start for your agreement to the terms of use; about usage figures it asks again when a part is added.
The current version is in the repository at `docs/PRIVACY.md`.
