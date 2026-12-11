# Lamella privacy statement

Draft of 10 December 2026, not yet legally reviewed. The German version (`DATENSCHUTZ.md`) is the
authoritative one.

## Who is responsible

Dorian Zwanzig\
c/o Eberswalde University for Sustainable Development (HNEE)\
Schicklerstraße 5, 16225 Eberswalde, Germany

Contact for questions and access requests: dorianzwanzig@gmail.com

## In short

Lamella has no server and no account. Reviews, decisions, full texts and your key stay on your computer.
The maker receives something from the app only if you agree: a sign of use at every start (see “Sign of use
at start”). Without your consent he receives nothing: no usage figures, no crash reports. Otherwise the app
on its own only checks for updates (can be switched off, see below); every other request happens only when
you start the function yourself or have set up a service for it.

## What is kept on your computer

- **Reviews:** one file per review in the app's data folder. It holds the bibliographic records, every
  decision as a signed event and the members' names.
- **Your key:** in the macOS Keychain, under “open-review-tool”. The app signs your decisions with it. The
  API key of an AI is kept there too.
- **Settings** and, if you load them, the indexes of the thesauri.
- **Full texts** stay where you put them: in your folder or in Zotero. The app reads them and never changes
  them.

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
- **Reproduction package:** meant for publication. It holds every event with pseudonymous ids, but no names
  and no abstracts. Someone who knows who was on the team may be able to link ids to people: that person's
  decisions can then be read. Settle this in the team before you publish a package.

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
| Sign of use at start | at every start of the released app, only with your consent | number of the installation, version of the app, kind of system (see below), encrypted | the maker's service (`usage-lamella.dorianzwanzig.de`) |
| Zotero | when you match full texts from Zotero | requests to Zotero on your own computer (`127.0.0.1`) | nobody outside your computer |

With an AI on your own computer (such as Ollama or LM Studio) nothing leaves your computer here either. The
lead can switch AI suggestions off for a whole review.

The requests to Crossref, OSF, the timestamping service, the thesauri, the check for updates and the sign of use name only “open-review-tool” as
their sender, no name and no email address.

**Full texts and AI:** for extraction the text of a full text goes to the AI service. Check that the full
text's licence and your agreement with the provider allow that.

## Pages the app opens in the browser

“Report a bug”, “User guide”, “Privacy statement”, “Terms of use”, “Star on GitHub” and “Buy a coffee” open
a page in your browser or a draft in your mail program. The app sends nothing in doing so. What you submit
there goes to GitHub (GitHub, Inc., USA), to Buy Me a Coffee (USA) or as an
email to the maker, under those services' terms.

A bug report contains what you write into the dialog, the versions of the app and of macOS, and the page of
the app you were on, without the ids of reviews. You see the whole text before you send it. An issue on
GitHub is public.

On every tenth start the app asks on the overview whether you would like to support its development. It
keeps the counter for this in a file on your computer; it is never sent.

## Sign of use at start (only with your consent)

So that the maker can see whether and how much Lamella is used, the app asks once on the overview whether it
may send a sign of use at every start. Nothing is preselected, and a no changes nothing about what the app
can do. As long as this statement still lacks details (in double square brackets), the app does not ask and
sends nothing; a development version never sends.

With your consent the app sends, once at every start:

- a random number made on your computer when you agreed (the number of the installation). It is not derived
  from your name, your computer or anything else about you;
- the version of the app;
- the kind of system, such as “macos aarch64” or “windows x86_64”, without a version and without the
  computer's name.

Nothing else: no names, no email address, nothing about your reviews, files or decisions. The settings show
exactly this message under “About Lamella”. Consent and number are kept in the file `usage.json` in the app's
data folder; they never go into a review or a package.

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
not fetch these details from Cloudflare and does not join them with the signs of use. Hetzner Online GmbH, at
which the server stands, logs nothing about a message.

The signs of use are stored on a server of Hetzner Online GmbH in Germany for 365 days and deleted after
that. Encrypted backup copies on the same server hold them for up to 14 days longer; then they are deleted
there too. They serve only the development of Lamella and are passed on to nobody but those named here.

**Switching it off:** in the settings under “About Lamella”, switch “Sign of use at start”. From then on the
app sends nothing more, and the number of the installation is deleted from your computer; if you switch it
on again, a new one is made.

## Planned: voluntary usage data

Not yet built in. Later you will also be able, separately and only if you switch it on, to share usage data
so that we can improve the app technically: which functions are used how often, how long operations take and
which errors occur. **Never the content:** no titles, abstracts, criteria, decisions, full texts, names or
identifiers of reviews. Before a version of the app sends any of this, this statement will say exactly what
is sent, to which server, how long it is kept and how to switch it off.

## Legal basis

The app sends the sign of use at start only with your consent (Art. 6(1)(a) GDPR; for storing and reading
the number of the installation on your computer § 25(1) TDDDG). You can withdraw it at any time; what was sent
until then is not affected. Otherwise the maker receives no personal data through the app. If you write him an email or an issue, he
processes what you wrote in order to answer and to fix the problem (Art. 6(1)(f) GDPR); emails are deleted
once the matter is settled. Requests to other services fall under those services' privacy statements and,
where there is one, your agreement with the service.

## Your rights

Where the maker holds data of yours (signs of use, an email, an issue), you have the right of access,
rectification, erasure, restriction, data portability, objection, and to lodge a complaint with a data
protection authority. To have signs of use deleted, name the number of the installation; the settings show it
as long as your consent stands. They are then deleted from the database at once and are gone from the backup
copies after 14 days at the latest.

## Changes

A newer version of the app may bring a newer statement, for instance when the planned voluntary usage data are added. The
current version is in the repository at `docs/PRIVACY.md`.
