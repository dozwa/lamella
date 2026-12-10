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
The maker currently receives no data from the app: no usage figures, no crash reports, no sign of life. On
its own, the app only checks for updates (can be switched off, see below); every other request happens only
when you start the function yourself or have set up a service for it. Usage statistics are planned but not
yet built in (see “Planned”).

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
| Zotero | when you match full texts from Zotero | requests to Zotero on your own computer (`127.0.0.1`) | nobody outside your computer |

With an AI on your own computer (such as Ollama or LM Studio) nothing leaves your computer here either. The
lead can switch AI suggestions off for a whole review.

The requests to Crossref, OSF, the timestamping service, the thesauri and the check for updates name only “open-review-tool” as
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

## Planned: usage statistics and voluntary usage data

Not yet built in. This version of the app sends none of it. We describe it here in advance so that you know
what is coming.

To justify the effort that goes into development, we want to learn in future whether and how much Lamella is
used. You will also be able to share usage data voluntarily so that we can improve the app technically. The
following applies:

- **Usage statistics:** count that an installation of Lamella is in use, for instance with the version of the
  app and of macOS. No names, no email addresses, no content of reviews.
- **Voluntary usage data:** only if you switch it on. This means which functions are used how often, how long
  operations take and which errors occur. **Never the content:** no titles, abstracts, criteria, decisions,
  full texts, names or identifiers of reviews.
- **Not linked to you:** The data are collected without names and without contact details. We do not link
  them to you unless you explicitly ask us to, for instance so that we can follow up an error you reported.
- **Only to improve the app:** The data serve the development of Lamella and nothing else. They are not
  passed on to third parties and not sold. A provider that runs the server processes them only on our behalf.

Before a version of the app sends any of this, this statement will say exactly what is sent, to which server,
how long it is kept and how to switch it off. The app will tell you before it sends anything for the first
time.

## Legal basis

The maker receives and stores no personal data through the app. If you write him an email or an issue, he
processes what you wrote in order to answer and to fix the problem (Art. 6(1)(f) GDPR); emails are deleted
once the matter is settled. Requests to other services fall under those services' privacy statements and,
where there is one, your agreement with the service.

## Your rights

Where the maker holds data of yours (an email, an issue), you have the right of access, rectification,
erasure, restriction, objection, and to lodge a complaint with a data protection authority.

## Changes

A newer version of the app may bring a newer statement, for instance when the planned usage statistics are added. The
current version is in the repository at `docs/PRIVACY.md`.
