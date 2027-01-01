# The Swedish translation

[`sv.po`](./sv.po) has the texts. This page is for whoever goes on with them: how they are written,
and the words that come up again and again, so that one thing has the same name everywhere.

## How the texts are written

- The user is “du”, or is left out. Buttons and commands are in the imperative: **Spara**,
  **Ångra**.
- Only the first word of a title, a button or a menu item has a capital, also where English has one
  in each word. In a sentence, a label that it names keeps its capital.
- Quotes are ”…” on both sides. The ellipsis (…), the dots (·) and the units stay.
- Keys have the names that GTK gives them: Ctrl, Alt, Skift, Upp, Ned, Vänster, Höger, Delete,
  Escape, Page Up, Page Down. Only Enter is not “Retur”, and Space is “Mellanslag”, as “Blanksteg”
  is the character. The packages that bring GTK along rename both in GTK's own texts too, see
  [`gtk_translations.py`](../packaging/gtk_translations.py).
- A question is in the imperative, as its button: “Ersätt spellistan?”.
- “Markerad” with a number agrees with what is selected, not with the whole: “1 av 5 filer markerad”,
  “2 av 5 filer markerade”.
- Compounds are one word, or have a hyphen after an abbreviation or a name: “spårnummer”, “CUE-fil”,
  “ID3v2-tagg”, “FLAC-filer”, “ReplayGain-värden”.
- The underscore stands before a letter that no other control of the same window has. A letter
  without a descender or an accent is easier to see underlined.
- A sentence that names a label, a button or a menu item has exactly the text of that label.
- Many English texts say “it” for a file that is named elsewhere. A file, a folder, a disc, a list
  and a tag are “den”. A subtrack, a name, a value, a field and a format are “det”.
- “could not” is “kunde inte” and “cannot” is “kan inte”, but “cannot access” is “kommer inte åt”.
  An error does not blame the user.
- “a save” is something that the user does: “när du sparar”.
- Names of formats, fields, programs and the folder `incoming` stay as they are.

## Words

The first table was agreed with the maintainer.

| English                    | Swedish                       |
| -------------------------- | ----------------------------- |
| tag, Edit Tags             | tagg, Redigera taggar         |
| Edit Tags (wizard)         | Redigera taggar (guide)       |
| library, Entire collection | bibliotek, Hela samlingen     |
| playlist, Now Playing      | spellista, Nu spelas          |
| track, subtrack            | spår, delspår                 |
| release, Release year      | utgåva, Utgivningsår          |
| label (a company)          | skivbolag                     |
| rating, favorite           | betyg, favorit                |
| Rename Files               | Byt namn på filer             |
| Convert Files, Rip Songs   | Konvertera filer, Rippa låtar |
| Look Up Tags               | Slå upp taggar                |
| template                   | mall                          |

### Files and the library

| English                 | Swedish                | Remark                                                                                                                                       |
| ----------------------- | ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| file, folder, subfolder | fil, mapp, undermapp   |                                                                                                                                              |
| drive, disc, CD         | enhet, skiva, cd-skiva | **This device** is “Den här enheten”, which fits any device. Where drives are in the same text, they are “lagringsenheter”.                  |
| delete                  | radera                 | Only for files and folders on a drive, so that nobody takes it for “ta bort från biblioteket”.                                               |
| remove                  | ta bort                | Also for “delete” where only something of the app goes, such as a template or a preset.                                                      |
| trash, Recycle Bin      | papperskorgen          |                                                                                                                                              |
| Refresh                 | Uppdatera              | For the library, and for the app. The tooltips of the two buttons tell them apart. The button that installs a new version is **Installera**. |
| missing, unavailable    | saknas, otillgänglig   | Missing files are gone from their folder. Unavailable ones also include those whose drive is not there.                                      |
| only in the library     | bara i biblioteket     |                                                                                                                                              |
| song                    | låt                    | Files and subtracks together, and what is on a CD.                                                                                           |
| file extension          | filändelse             |                                                                                                                                              |
| CUE sheet, CUE file     | CUE-lista, CUE-fil     | The list can also be in the tags of a file. Where only the file can be meant, it is “CUE-fil”.                                               |
| check mark, select      | ikryssad, markerad     | What is checked is “ikryssat”. What is selected in a list is “markerat”.                                                                     |
| issue                   | problem                |                                                                                                                                              |
| guide (the website)     | manual                 | “Guide” is the wizard.                                                                                                                       |

### Tags and the tag editor

| English                 | Swedish                            | Remark                                                                                                         |
| ----------------------- | ---------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| field                   | fält                               | Where a file stores a tag, such as `TPE1`.                                                                     |
| kind of metadata        | slags metadata                     | Such as ID3v2 or APEv2.                                                                                        |
| Tag Mapping             | Taggkoppling                       | Not “mappning”, which looks like it is about folders. A mapped field is “kopplat”, an unmapped one “okopplat”. |
| custom tag              | egen tagg                          |                                                                                                                |
| column, row, cell       | kolumn, rad, cell                  |                                                                                                                |
| edit (what was changed) | ändring                            |                                                                                                                |
| pending, unsaved        | osparad                            |                                                                                                                |
| Apply                   | Verkställ                          |                                                                                                                |
| discard (changes)       | stänga utan att spara, ta bort     | Never “förkasta”, which is too formal. Say what happens to the changes.                                        |
| split (verb, noun)      | dela upp, uppdelning               |                                                                                                                |
| joiner                  | bindeord                           | “feat.” or “&” between two artists.                                                                            |
| sort order, Artist sort | sorteringsnamn, Artist (sortering) | The tags that a list is sorted by.                                                                             |
| credits, people         | medverkande, personer              |                                                                                                                |
| performer, musicians    | musiker                            | With an instrument or a voice.                                                                                 |
| computed column         | beräknad kolumn                    |                                                                                                                |
| pattern, placeholder    | mönster, platshållare              |                                                                                                                |
| cleanup rule            | rensningsregel                     |                                                                                                                |
| Uppercase, Lowercase    | Versaler, Gemener                  | Title case is “Inledande versaler”, sentence case “Meningsform”.                                               |
| preset, default         | förinställning, standard           |                                                                                                                |
| Preview                 | Förhandsvisning                    |                                                                                                                |
| Save Information        | Information om sparandet           |                                                                                                                |
| consistent, unsure      | jämnt, osäkert                     | For a calculated BPM.                                                                                          |

### Sound and playback

| English                  | Swedish                         | Remark                                                                |
| ------------------------ | ------------------------------- | --------------------------------------------------------------------- |
| bitrate, sample rate     | bithastighet, samplingsfrekvens |                                                                       |
| lossless, lossy          | förlustfri, med förlust         | “Lossy” has no short adjective that is as well known as “förlustfri”. |
| loudness, level, volume  | ljudstyrka, nivå, volym         |                                                                       |
| gain, peak               | förstärkning, toppvärde         |                                                                       |
| encoder                  | kodare                          |                                                                       |
| equalizer, preamp        | equalizer, förstärkning         | The equalizer preset Flat is “Neutral”.                               |
| crossfade                | övertoning                      |                                                                       |
| shuffle, repeat          | blanda, upprepa                 |                                                                       |
| Play … Next              | Spela upp … som nästa           | “Härnäst” is too formal.                                              |
| visualizer, theater mode | visualisering, bioläge          |                                                                       |
| cover                    | omslag                          |                                                                       |
| lyrics                   | låttext                         |                                                                       |
| reading (of a CD)        | läsning                         |                                                                       |
