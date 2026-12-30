# Tradurre l'app in italiano

Si traducono solo le parole che una persona legge o sente: `Text`, `Label`, `Button`, titoli, prompt, `accessibilityLabel`,
messaggi d'errore, stati, frasi dette sulle lenti, titoli e descrizioni degli `AppIntent`.

Restano come sono, perché le leggono gli occhiali, il relay, il salvataggio o altre prove:

- chiavi di `UserDefaults`, nomi di file, URL, identificatori, `rawValue`, nomi JSON, `LinkJournal.note`, `OnPhoneLog.note`, `Crumbs`, commenti;
- le parole sul filo verso gli occhiali: `"overdue"`, `"today"`, `"tmrw"`, giorni e mesi inglesi, `AM/PM`, `"Next: "`, `"REC"`, `"LISTENING"`,
  `"Needs you: "`, `"listening"`, `"thinking"`, `"translating"`, `"idle"`, `"blocked"`, `"working"`, `"done"`, `"yes"`, `"continue"`, `"no"`, `"stop"`,
  le parole del cielo (`"Clear"`, `"Rain"`…), e tutto `Lens/Resources/prompts`;
- testi con cui il codice confronta qualcosa (`==`, `contains`, `hasPrefix`, `switch`): prima di cambiarne uno cercare dove è usato;
- le stringhe che vanno a un modello (prompt).

Come si scrive: italiano di tutti i giorni, «tu», frasi corte, niente trattini lunghi. L'app si chiama «Occhiali» al posto di «Lens».
«relay» = «il tuo computer», «glasses» = «occhiali», «dashboard» = «schermata», «wake phrase» = «frase per chiamare», «settings» = «impostazioni»,
«record/recording» = «registra/registrazione», «meeting» = «riunione», «hosted app» = «app degli occhiali», «crown» = «rotella».
Le interpolazioni `\(…)`, gli escape `\u{…}` e i segnaposto `%@`, `%d`, `%.0f` restano identici. I plurali inglesi fatti in codice
(`count == 1 ? "" : "s"`) si riscrivono con le parole italiane giuste. Le date mostrate usano `Locale(identifier: "it_IT")`.

Fine riga e rientri restano quelli del file. Alla fine il controllo della sintassi deve dare `uscita 0`:

    powershell -File ios/controlla.ps1
