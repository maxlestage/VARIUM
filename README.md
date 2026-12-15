# Varium

> **Un document. Toutes ses possibilités.**

Varium est un éditeur de documents à variables, écrit entièrement en Rust avec
[egui](https://github.com/emilk/egui). On écrit `{{prénom}}`, `{{nom}}` ou
`{{montant}}` dans un document, on change une valeur une seule fois, et toutes ses
occurrences sont mises à jour sans toucher aux autres champs.

Varium est une **application de bureau** (Linux, macOS, Windows). Il n'y a pas de
version en ligne : vos documents restent sur votre ordinateur.

- **Site de présentation** : <https://maxlestage.github.io/VARIUM/>
- **Télécharger** (dernière version) :
  [Windows](https://github.com/maxlestage/VARIUM/releases/latest/download/varium-windows-x86_64.zip) ·
  [macOS](https://github.com/maxlestage/VARIUM/releases/latest/download/varium-macos.zip) (Apple Silicon et Intel) ·
  [Linux](https://github.com/maxlestage/VARIUM/releases/latest/download/varium-linux-x86_64.tar.gz) —
  mode d'emploi sur la [page Installer](https://maxlestage.github.io/VARIUM/installer/)
- **Depuis les sources** : `cargo install --git https://github.com/maxlestage/VARIUM varium --locked`, puis `varium`

Une nouvelle version se publie en poussant un tag : `git tag v0.8.0 && git push origin v0.8.0`.
Le workflow `.github/workflows/release.yml` compile alors les trois binaires et les joint à
la Release GitHub (il se lance aussi à la main depuis l'onglet Actions).

## Trois applications, une suite

Comme LibreOffice, Varium réunit trois modules dans la même fenêtre (sélecteur en haut) :

| Module | Pour | Points forts |
|---|---|---|
| 📝 **Documents** | courriers, factures, contrats | champs `{{…}}`, mise en page, publipostage (un fichier ou un ZIP), comparaison de versions, légendes et renvois, exports PDF/ODT/DOCX/RTF/EPUB |
| 📊 **Classeur** | tableaux, budgets, calculs | formules en français et en anglais (`=SOMME(A1:A9)` / `=SUM(…)`), colonnes et lignes entières (`=SOMME(B:B)`, `=SOMME(2:2)`, `'Feuille 2'!C:C`), plusieurs feuilles, formats (€, %, dates), tri, recopie, mise en forme conditionnelle, volets figés, 8 graphiques, Valeur cible et Solveur, feuille de prévision, anomalies et doublons, ouvre et enregistre XLSX, ODS, CSV |
| 🎞 **Présentation** | diaporamas | dispositions, thèmes, transitions, notes de l'orateur, `{{champs}}` partagés, images et formes, diaporama plein écran (F5), mode présentateur sur deuxième écran, quiz et sondages, ouvre PPTX et ODP, exports PDF, ODP (Impress), HTML, GIF animé |

L'interface est disponible en français, anglais, espagnol, allemand, italien et portugais (bouton 🌐 en haut à droite, ou automatique selon le système). Sur macOS, la barre de menus native suit le module actif.

## Écrire dans plusieurs langues

Document → **Langue** : français, anglais, espagnol, allemand, italien ou portugais.

- **Formats** : dates (« 1er mars 2026 », « 1 March 2026 », « 1. März 2026 »…), nombres et
  montants (« 12 500,00 € », « €12,500.00 », « 12.500,00 € ») selon la langue.
- **Typographie automatique** : « » avec espaces insécables en français, “ ” en anglais et
  en portugais, „ “ en allemand, «» en espagnol et en italien ; apostrophe ’, points de
  suspension, tirets.
- **Révision** (onglet de l'inspecteur) : doubles espaces, mots répétés, majuscule en début
  de phrase, espaces autour de la ponctuation (insécables en français, aucune ailleurs),
  ¿ ¡ en espagnol, a/an et « I » en anglais, accents fréquents en italien, parenthèses non
  fermées ; correction en un clic, remarques soulignées dans le texte.
- **Aide → Écrire en plusieurs langues** : les règles de chaque langue.
- Les exports portent la langue (HTML `lang`, ODT, DOCX, EPUB).

- **Orthographe** : vrais dictionnaires Hunspell (ceux de l'ordinateur, importés ou téléchargés depuis LibreOffice), fautes soulignées pendant la frappe, suggestions au clic droit, dictionnaire personnel.

## Fonctionnalités

**Comme LibreOffice Writer**

- **Barre de menus** Fichier, Édition, Affichage, Insertion, Format, Outils, Aide, et
  **barre d'outils** : styles de paragraphe, gras, italique, souligné, barré,
  alignement, listes, champs, tableau, saut de page.
- **Raccourcis de Writer** : Ctrl+B/I/U, Ctrl+1/2/3 (titres), Ctrl+0 (corps de texte),
  Ctrl+E/R/L (alignement), F12 / Maj+F12 (listes), Ctrl+Entrée (saut de page),
  Ctrl+Z/Y, Ctrl+F/H, Ctrl+S (enregistrer), Ctrl+Maj+S (enregistrer sous), Ctrl+P.
- **Fichiers comme Writer** : Ctrl+S réécrit le fichier ouvert (écriture atomique),
  « Enregistrer sous… », indicateur • de modifications non enregistrées dans le titre
  de la fenêtre, confirmation avant de fermer, de créer ou d'ouvrir un autre document,
  menu « Documents récents », sauvegarde de secours automatique toutes les 30 s
  (restaurée après un plantage ou une coupure).
- **Vue page** : de vraies feuilles A4, A5, Lettre ou Légal, en portrait ou en paysage,
  avec marges, en-tête, pied de page, numéros « Page 1 sur 3 », pagination
  automatique (veuves et orphelines, notes de bas de page en bas de leur page) et zoom ;
  la même mise en page que le PDF. Police Liberation Serif ou Sans, celles de LibreOffice.
  **Vignettes des pages** dans une barre latérale (Affichage → Vignettes des pages),
  comme Pages : un clic mène à la page.
- **Mise en forme du paragraphe** (inspecteur Format → Paragraphe) : retraits, alinéa,
  interligne (simple, 1,15, 1,5, double, exact), espaces avant et après, couleur du
  texte et surlignage ; dans tous les exports.
- **Signature manuscrite** (Insertion → Signature…) : dessinée à la souris ou au pavé
  tactile (trait lissé), gardée sur l'ordinateur pour la réutiliser ou intégrée au
  document ; en traits vectoriels dans la page et le PDF, en SVG en HTML, en image en
  ODT, DOCX et RTF.
- **Éditeur mis en forme** : le gras s'affiche en gras, les titres en grand, les marques
  restent discrètes.
- **Rechercher et remplacer**, **annuler et rétablir**, **barre d'état** (pages, mots,
  caractères, champs, zoom).

**Ouvrir Word et LibreOffice, réviser à plusieurs**

- **Ouvrir .docx et .odt** (Fichier → Ouvrir, glisser-déposer, palette, documents récents) :
  titres, paragraphes, gras, italique, souligné, barré, listes à plusieurs niveaux
  (puces et numéros), tableaux (en-tête, alignement des colonnes), liens, alignement,
  sauts de page, notes de bas de page (`[^1]`), table des matières (`\sommaire`), format
  du papier, orientation, marges, police, langue, en-tête et pied de page (numéros de
  page). Les images ne sont pas importées : un commentaire marque leur place. Les
  commentaires et modifications suivies de Word ou de LibreOffice deviennent des marques
  de révision. Enregistrer crée un document Varium, l'original n'est jamais réécrit ;
  un fichier abîmé donne un message clair, jamais un plantage.
- **Comparer avec…** (Fichier) : un autre document (Varium, Word, OpenDocument, texte),
  version d'origine ou révisée, est comparé paragraphe par paragraphe puis mot à mot ;
  résumé des différences, puis les différences deviennent des modifications suivies à
  accepter ou refuser une à une, et un **PDF de comparaison** (ajouts en vert,
  suppressions barrées en rouge).
- **Commentaires et suivi des modifications** (Outils → Révision, onglet « Modifications »
  de l'inspecteur) : « Suivre les modifications » marque ce que vous tapez (`{++ajout++}`,
  `{--suppression--}`, `{~~ancien~>nouveau~~}`), signé de votre nom et de la date ;
  « Commenter la sélection » (`{==passage==}{>>remarque<<}`) ; Accepter / Refuser chaque
  marque, Tout accepter / Tout refuser, aller au texte. Les marques sont colorées dans
  l'éditeur. Les exports montrent la version finale (ou les marques, en option : ajouts
  soulignés, suppressions barrées, commentaires en notes).
- **Modèles intelligents** : Fichier → « Créer un modèle à partir de ce document » repère
  les dates, montants, e-mails et noms (Détecter les champs), vide les champs et prépare
  une question par champ (« Quel est le nom du client ? »), dans la galerie de vos
  modèles. « Nouveau à partir d'un modèle » (et l'accueil) pose ensuite les questions une
  à une — progression, Précédent / Suivant, saisie adaptée (calendrier, montant, liste de
  choix, oui/non) — puis écrit le document. Sept **lettres types** fournies en six
  langues : résiliation, réclamation, relance de facture, attestation d'emploi, demande
  de congés, lettre de motivation, mise en demeure de payer.
- **Badge « 3 champs possibles »** dans la barre d'état quand on colle ou ouvre un texte qui
  contient des dates, montants, e-mails ou noms répétés : un clic ouvre la détection.
- **Lire à voix haute** (Outils) : la sélection, ou le document depuis le curseur, lue par
  la synthèse vocale du système (`say` sur macOS avec une voix de la langue du document,
  `espeak-ng`, `espeak` ou `spd-say` sous Linux, PowerShell sous Windows), phrase par
  phrase, la phrase lue surlignée ; Pause / Reprendre / Arrêter dans la barre d'état.

**Comme Pages, et natif sur Mac**

- **Inspecteur** à droite, comme dans Pages : onglets Format (styles de paragraphe,
  police, alignement, espacement, insertion), Document (mise en page, statistiques),
  Champs et Plan (titres cliquables).
- **Galerie de modèles** au premier lancement, **plein écran** (⌃⌘F) et **mode
  concentration** (F11 ou Ctrl+Maj+F, ⌘⇧F) : menus et panneaux masqués, texte au centre,
  paragraphe en cours mis en avant, défilement « machine à écrire » ; Échap pour sortir.
- **Historique des versions**, comme Pages ou Time Machine (Fichier → Historique des
  versions…, Ctrl+Maj+H) : une version à chaque enregistrement, toutes les cinq minutes
  d'écriture et avant les grosses opérations (Tout corriger, Tout remplacer, renommage…),
  sans doublon et dans une taille limitée ; heure, nombre de mots et résumé de ce qui a
  changé ; comparaison mot à mot (dans le texte ou côte à côte, ajouts en vert, retraits
  en rouge), « Restaurer cette version », « Copier le texte », versions nommées
  (« Marquer cette version… », jamais effacées).
- **Objectif de mots** avec un anneau de progression dans la barre d'état, mots de la
  session, temps de lecture et de parole, et **lisibilité** selon la langue (Flesch–Kandel
  en français, Flesch en anglais, Fernández-Huerta en espagnol, Amstad en allemand,
  Gulpease en italien, Flesch adapté en portugais) expliquée en mots simples
  (inspecteur → Document).
- **Collage intelligent** : un texte copié depuis un navigateur, Word, LibreOffice ou
  Google Docs garde ses titres, gras, italique, listes, liens et tableaux ; des cellules
  de tableur ou un CSV deviennent un tableau ; une adresse collée sur une sélection en
  fait un lien ; le Markdown est converti. Ctrl+Maj+V colle du texte brut.
- **Correction automatique pendant la frappe** (Outils, selon la langue) : majuscule en
  début de phrase, « BOnjour » → « Bonjour », fautes de frappe courantes, (c) → ©,
  1/2 → ½, -> → →, ... → …, guillemets et apostrophe typographiques ; un Ctrl+Z juste
  après rend le texte tapé.
- **Remplir comme un formulaire** (Outils) : les champs du document deviennent des
  questions (libellés lisibles, calendrier pour les dates, listes de choix tirées des
  `{{si champ = valeur}}`, cases à cocher), avec validation et l'aperçu de la page à côté.
- **Détecter les champs** (Outils, Ctrl+K) : dans un document déjà écrit, Varium repère
  les dates, montants (`1 250,50 €`), adresses e-mail, numéros de téléphone et noms qui
  reviennent, et propose d'en faire des `{{champs}}` en un clic (noms modifiables, cases à
  cocher). Chaque champ garde la valeur d'origine : le document ne change pas, mais il
  devient un modèle réutilisable (publipostage compris). Annulable avec Ctrl+Z.
- **Prêt à envoyer** (Fichier → Prêt à envoyer…) : un dernier contrôle avant d'envoyer un document. Varium signale les champs `{{…}}` restés vides, les modifications proposées ou commentaires de relecture jamais traités et les remarques de révision, puis exporte le PDF sous un nom de fichier propre (sans accents ni espaces : `Lettre-de-relance-Eric.pdf`). Le contrôle ne bloque jamais : on peut exporter quand même. **✉ Préparer le courriel…** rédige en plus le message qui accompagne le PDF, dans la langue du document : objet tiré du titre, salutation, résumé par le premier vrai paragraphe (l'adresse, la date et « Madame, Monsieur, » sont sautés), annonce de la pièce jointe, formule de politesse et votre nom ; le destinataire est repris d'un champ « courriel / e-mail » (pas celui de l'expéditeur). Tout reste modifiable. « Exporter le PDF et ouvrir la messagerie » enregistre le PDF puis ouvre votre messagerie sur ce message : sous Linux, le PDF y est joint automatiquement (`xdg-email`) ; sous macOS et Windows, le Finder ou l'Explorateur montre le PDF à glisser dans le message. « Copier le message » sert pour un webmail.
- **Relance automatique** (Fichier → Relances…) : quand le document envoyé avec « Prêt à envoyer » est une **facture** ou un **devis** (reconnu à son titre, à son en-tête ou à ses champs, dans les six langues), une case « 🔔 Me proposer de relancer… » est cochée d'office. Varium retient alors l'envoi : numéro (`{{numero_facture}}`, « Facture n° F-2026-014 »…), client (champ « client », « nom_client », sinon le nom tiré de l'adresse `marc.dupont@…`), montant (champ « total TTC », sinon la ligne « Total TTC : … » du document, même calculée par formule), date et champs du document. Quinze jours plus tard, l'accueil affiche **« À relancer : Relancer Marc pour le devis n° 3 ? »** ; « Préparer la relance » ouvre le courriel de relance déjà rédigé dans la langue du document (rappel du numéro, de la date d'envoi et du montant, question polie, formule de politesse). Pour une facture, **📝 Lettre de relance…** ouvre la lettre type « Relance de facture » avec les réponses déjà remplies (numéro, date, montant, client, échéance à huit jours, et votre entreprise, ville et nom repris de la facture) : il suffit de vérifier. « ✔ Facture réglée » arrête le suivi, « ⏰ Rappeler dans 7 jours » repousse le rappel, et chaque relance faite repousse la suivante de quinze jours. Le suivi reste sur votre ordinateur, dans les préférences de Varium.
- **Relance graduée** (Fichier → Relances…) : le ton monte d'un cran à chaque relance restée sans effet. La première est courtoise (« peut-être un simple oubli ») ; la deuxième est **ferme** : elle rappelle la date de votre précédente relance, fixe une date limite à huit jours et, pour une facture, rappelle les pénalités de retard et l'indemnité forfaitaire de 40 € pour frais de recouvrement (article L441-10 du Code de commerce en français, loi du pays pour l'espagnol, l'allemand, l'italien et le portugais) ; la troisième est le **dernier avis avant mise en demeure**, avec les dates des relances précédentes et l'offre d'un paiement échelonné. Pour un devis, la deuxième demande si le projet est toujours d'actualité et propose de l'adapter, la dernière le classe poliment sans suite. Le ton proposé est coché (✓) mais reste modifiable d'un clic (Courtois, Ferme, Dernier avis), et un rappel signale que les pénalités ne valent qu'entre professionnels. Au dernier avis, **📮 Mise en demeure…** ouvre la lettre type « Mise en demeure de payer » (recommandé avec accusé de réception) déjà remplie avec les champs de la facture.
- **Le bon moment pour relancer** (Fichier → Relances…) : chaque « ✔ Facture réglée » (ou « Devis accepté ou refusé ») retient sa date. Dès que Varium connaît au moins deux règlements d'un client (même adresse, sinon même nom), il en tire son délai habituel — la médiane de ses six derniers règlements, pour qu'un retard exceptionnel ne fausse rien — et cale le premier rappel de ses nouvelles factures quelques jours après ce délai au lieu de quinze jours fixes (jamais avant une semaine, jamais après deux mois et demi). Le suivi l'annonce (« 💡 Marc règle d'habitude en 31 jours (2 factures) — le premier rappel est calé sur ce délai »), la liste montre « réglé le 3 octobre 2026, en 32 jours », et l'accueil rassure plutôt que d'alarmer : « ⏳ Marc règle d'habitude en 31 jours : pas d'inquiétude pour la facture n° 3 avant le 4 janvier 2027 ». Un client qui paie vite est au contraire rappelé plus tôt.
- **Réglée quand ?** et **Le client qui ralentit** (Fichier → Relances…) : « ✔ Facture réglée » demande la date du règlement — Aujourd'hui, Hier, Il y a une semaine ou n'importe quelle date du calendrier (jamais avant l'envoi ni dans le futur) — car le virement arrive souvent avant qu'on y pense ; les habitudes apprises restent ainsi justes. Et Varium prévient quand un client sort de ses habitudes : « ⚠ retard inhabituel : Marc règle d'habitude en 10 jours » dès que l'attente atteint le double de son délai habituel (et au moins une semaine de plus), ou « ⚠ Léa paie de plus en plus tard (6 → 15 → 30 jours) » quand ses trois derniers règlements s'allongent nettement. L'alerte apparaît à l'accueil et dans le suivi, avec le conseil d'un appel aimable plutôt qu'un rappel écrit.
- **Relevé de compte client** (Fichier → Relances…, bouton **📄 Relevé de compte**) : un clic ouvre, comme nouveau document, le relevé de toutes les factures suivies du client choisi (même adresse, sinon même nom ; les devis n'y entrent pas) : un tableau de la plus ancienne à la plus récente avec le numéro, la date, le montant et l'état — « Réglée le 31 octobre 2026 » ou « En attente depuis 42 jours (relancée 1 fois) » —, puis le total facturé, le déjà réglé et le **reste à payer**, et une phrase qui demande le solde avant une date limite à huit jours (ou remercie le client si tout est réglé). Le relevé est écrit dans la langue de ses factures (six langues), signé de votre nom, et se joint à la relance ou s'imprime pour un rendez-vous ; Ctrl+Z ramène le document précédent.
- **Relevé qui part tout seul** (Fichier → Relances…) : quand le client a au moins deux factures en attente, la relance ferme (et le dernier avis) coche d'office **📎 Joindre le relevé de compte (2 factures en attente, 530,10 €)**. Le courriel annonce alors, juste avant la formule de politesse et dans la langue de la facture, « Vous trouverez également ci-joint le relevé de votre compte : 2 factures restent en attente, pour 530,10 € au total. Vous pouvez ainsi tout régler en une seule fois. » ; **✉ Ouvrir la messagerie** enregistre le relevé en PDF à côté de la facture (`Releve-de-compte-Marc-2026-12-14.pdf`) et l'ajoute en pièce jointe (Linux), ou ouvre le dossier pour le glisser dans le message (macOS, Windows). Le client voit d'un coup tout ce qu'il doit et règle en une seule fois. La case se décoche à tout moment ; elle reste proposée, décochée, pour une relance courtoise.
- **Un seul virement, une seule ligne** (Fichier → Relances… → ✔ Facture réglée) : quand le client a d'autres factures en attente, Varium demande le **montant reçu** (déjà rempli avec celui de la facture), avec **Cette facture (1 200,00 €)** et **Tout le solde (1 730,10 €)** en un clic. Si le montant solde plusieurs factures — tout le compte, les plus anciennes d'abord, ou la seule combinaison exacte qui comprend la facture choisie —, « 💡 Ce virement règle 3 factures de Marc : les marquer toutes réglées (n° 3, n° 5, n° 7) » est coché d'office, et **Valider** les marque toutes réglées à la même date. Un montant qui ne correspond à rien le dit, et seule la facture choisie est marquée ; en cas de doute (deux combinaisons possibles), Varium ne devine pas.
- **Le virement qui ne tombe pas juste** (Fichier → Relances… → ✔ Facture réglée) : le **montant reçu** est demandé pour toute facture dont le montant est connu. S'il manque quelque chose, Varium le dit (« Il manque 700,00 € par rapport à ce qui est dû ») et propose **Règlement partiel** — la facture reste suivie pour le reste, la liste affiche « reste 700,00 € sur 1 200,00 € », et la prochaine relance remercie pour ce qui a été reçu et réclame le reste exact (courriel dans la langue du document, lettre « Relance de facture » remplie avec le reste) — ou **Écart accepté** — frais bancaires, escompte, arrondi : la facture est soldée et l'écart noté. Un petit écart (1 €, ou jusqu'à 3 % dans la limite de 25 €) choisit d'office l'écart accepté. Le relevé de compte compte les acomptes (« 500,00 € déjà reçus, reste 700,00 € »), « Tout le solde » et la reconnaissance des virements groupés ne retiennent que les restes dus, un trop-perçu est signalé, et les anciens suivis restent lisibles (`Envoi::encaisser`, `releve::manque`).
- **Le client de l'année** (Fichier → Bilan de l'année…, ou **🏆 Bilan de l'année** dans les relances ; proposé à l'accueil du 15 décembre à la fin janvier, jusqu'à ce qu'on l'ouvre) : le bilan des factures suivies, client par client — nombre de factures, facturé, réglé, reste à payer et délai moyen de règlement —, avec le total de l'année. Varium met en avant le **🥇 meilleur payeur** (délai moyen le plus court sur au moins deux règlements), les clients **⚠ à surveiller** (facture en attente depuis 45 jours ou plus, ou trois délais de règlement qui s'allongent ; relevé de compte et suivi en un clic) et les **💛 plus fidèles** (au moins deux factures dans l'année), à qui une **lettre de remerciement** ou un **courriel** est déjà rédigé dans la langue de leurs factures (six langues) : nombre de collaborations, merci pour la ponctualité quand ils règlent vite, vœux de fêtes en décembre ou de bonne année en janvier (`varium_core::bilan`).
- **Relire le classeur** (Données → Relire le classeur…) : le même contrôle avant envoi pour le Classeur. Varium liste les cellules en erreur (`#REF!`, `#DIV/0!`…), les nombres écrits comme du texte (que les totaux ignoreraient), les formules qui ne suivent pas leurs voisines ou les valeurs tapées à la main au milieu d'une colonne de formules, les lignes en double, et les **totaux qui ne comptent pas toute leur liste** : la fin (« B6 : ce total ne compte pas B5, tapée juste après sa liste » — des montants collés ou recopiés entre la plage et le total), le début (« ce total ne compte pas B2, en tête de sa liste » — une ligne insérée sous l'intitulé, après un tri) ou une ligne sautée dans une somme en chaîne (`=B2+B3+B5` oublie B4) ; et les **totaux qui comptent la ligne d'à côté** (« E8 : ce total compte la ligne 7 au lieu de la sienne (ligne 8), contrairement à ses voisins » — `=SOMME(B7:D7)` en E8 après un collage décalé ou une formule retapée, au milieu de totaux qui comptent chacun leur ligne ; de même un total de colonne qui compte la colonne voisine) : seule une majorité claire de voisins de même forme fait foi, et une colonne « valeur de la ligne précédente » (`=B7` en C8, C9…) reste juste ; par prudence, un nombre au-dessus d'une liste n'est signalé que sous un intitulé en texte, une année sous un titre reste un intitulé, et `=B2+B4+B6` (une ligne sur deux) est respecté ; un clic mène à la cellule. Rien n'est modifié ni bloqué sans votre accord : le bouton **Corriger** de chaque remarque, ou **✨ Tout corriger**, transforme les nombres-texte en vrais nombres, recopie la formule attendue, prolonge la plage du total jusqu'à la première et la dernière valeur (ou ajoute la case sautée), ramène un total décalé sur sa propre ligne et supprime les lignes en double (jamais une ligne que des formules utilisent). Les erreurs de calcul restent à vérifier à la main ; Ctrl+Z annule tout le lot d'un coup.
- **Le classeur se relit tout seul** (Affichage → Le classeur se relit tout seul, activé par défaut) : comme un correcteur d'orthographe pour les chiffres. Une fois la saisie calmée, Varium refait discrètement cette relecture après chaque modification, souligne d'une vague les cellules concernées (orange : à corriger, bleu : simple conseil, comme une ligne en double) et affiche une pastille « 2 points à vérifier » dans la barre d'état. Au survol d'une cellule soulignée, l'info-bulle dit ce qui ne va pas ; un clic sur la pastille ouvre la liste avec **Corriger** et **✨ Tout corriger**. Sur un très grand classeur (plus de 50 000 cellules remplies), la relecture automatique se met en pause pour ne pas ralentir la saisie.
- **Pourquoi cette valeur a changé ?** (Données → Pourquoi cette valeur a changé ?…, ou clic droit sur une cellule) : votre total n'est plus le même et vous ne savez pas pourquoi ? Varium remonte tout ce dont la cellule dépend, de formule en formule et de feuille en feuille, et compare avec le classeur tel qu'il était à l'ouverture. Il affiche l'écart (« 1 250 € → 1 480 € (+230 €) »), puis la liste de ce qui a été modifié — valeur retapée, cellule vidée ou remplie, formule réécrite — avec l'ancienne et la nouvelle valeur ; les sous-totaux qui ont suivi sont rangés à part dans « Étapes du calcul ». Dans la grille, les modifications sont encadrées en orange et les étapes en pointillés bleus ; un clic sur une ligne mène à la cellule. **Repartir d'ici** prend les valeurs actuelles comme nouveau point de comparaison. Rien n'est modifié.
- **Qui dépend de moi ?** (Données → Qui dépend de moi ?…, ou clic droit sur une cellule) : avant de toucher à un chiffre, Varium descend toutes les formules qui l'utilisent, de feuille en feuille, jusqu'aux **totaux** (les résultats que plus rien n'utilise), nommés d'après les intitulés de la ligne et de la colonne (« Solde · Décembre »). Tapez une autre valeur dans « Essayer une autre valeur », ou cliquez sur **Effacer** : la fenêtre montre ce que chaque total deviendrait (« 1 480 € → 1 250 € (−230 €) ») sans rien modifier, et **Appliquer cette valeur** l'écrit pour de bon (Ctrl+Z pour revenir). Pendant la saisie d'une cellule, l'aperçu s'affiche déjà dans la barre d'état : « ↯ Ce changement modifierait 3 cellules calculées, dont Solde · Décembre : … ». Dans la grille, la cellule étudiée est encadrée en violet, les totaux en vert, les étapes en pointillés bleus.
- **Garde-fou des totaux** (Données → Garde-fou sur la cellule…, ou clic droit) : épinglez une règle sur une cellule — *jamais négatif*, *au moins…*, *au plus…*, *entre… et…*, *toujours égal à…* (« 100 % » se tape tel quel) — avec, si vous voulez, la raison (« le compte joint ne doit pas être à découvert »). Ensuite, **pendant que vous tapez** n'importe où dans le classeur, avant même de valider, la barre d'état prévient en rouge si la saisie ferait franchir le garde-fou, même de feuille en feuille : « 🛡 Solde (B3) passerait à −200,00 € (garde-fou : jamais négatif) » ; Échap abandonne, Entrée valide quand même (Ctrl+Z pour revenir). Les cellules gardées portent un petit coin bleu (rouge quand la règle est franchie), leur règle s'affiche au survol, une pastille « 🛡 1 garde-fou franchi » mène aux cellules concernées, et la fenêtre liste tous les garde-fous du classeur. Les garde-fous sont enregistrés avec le classeur et suivent leur cellule quand on insère ou supprime des lignes et des colonnes.
- **Garde-fous suggérés** (Données → Garde-fous suggérés…) : pas besoin de chercher quoi surveiller, Varium le devine. Il repère les **soldes** calculés (« Solde », « Reste », « Disponible », *Balance*, *Saldo*, *Kontostand*… dans les six langues) → *jamais négatif* ; les **parts** qui font 100 % (une somme de pourcentages, ou 100 sous un intitulé « % ») → *toujours égal à 100 %* ; et les **plafonds** (un intitulé « Plafond », « Limite », « Maximum »… à côté d'un nombre) → le total tout proche *au plus* ce plafond. Seules les règles respectées en ce moment sont proposées. Tant que le classeur n'a aucun garde-fou, une pastille discrète « 💡 3 garde-fous suggérés » l'annonce dans la barre d'état ; dans la fenêtre, « Épingler » une à une ou « Tout épingler » d'un clic (une seule étape d'annulation), la raison étant gardée comme note. « Ne plus proposer » fait taire la pastille pour ce classeur.
- **La colonne se présente** (Affichage → La colonne se présente, activé par défaut) : tapez un intitulé connu en tête d'une colonne — « Date », « Quantité », « Prix unitaire », « Montant TTC », « Taux de TVA »… (reconnus dans les six langues, sans tenir compte des accents) — et un bandeau propose d'un clic le format qui va avec : date, nombre entier, monétaire ou pourcentage, sur toute la liste et vingt lignes de plus pour les prochaines saisies. À côté des bonnes colonnes, il propose aussi la formule de chaque ligne : « Total » à côté d'une quantité et d'un prix unitaire donne `=B2*C2`, « TTC » à côté d'un HT et d'une TVA donne `=B2*(1+C2)` (ou `=B2*(1+C2/100)` pour un taux tapé en « 20 », `=B2+C2` pour un montant de TVA), « TVA » à côté d'un HT et d'un taux donne `=B2*C2`. Une « TVA » seule devient un pourcentage ou un montant selon les valeurs déjà tapées. Varium reste prudent : rien si la colonne contient du texte, un format déjà choisi n'est jamais remplacé, un taux tapé en « 20 » ne devient pas 2 000 %, la formule s'arrête avant la ligne du total. « Appliquer » se défait d'un seul Ctrl+Z (moteur : `varium-calc/src/presente.rs`).
- **Le tableau se complète** (Affichage → Le tableau se complète, activé par défaut) : quand vous ajoutez une ligne au bout d'une liste à intitulés (au moins trois lignes), ou juste après « La colonne se présente », un bandeau propose d'un clic la ligne de total juste dessous : somme des montants, des quantités et des montants de TVA, moyenne des pourcentages (une remise moyenne), le mot « Total » dans la première colonne, en gras et au format de la colonne. Si la liste dépasse l'écran, il propose aussi de figer l'en-tête pour garder les intitulés sous les yeux. Varium reste prudent : pas de somme des dates, années, numéros, codes, prix unitaires à côté d'une quantité ni taux de TVA ; rien si la liste a déjà son total (`SOMME`, `SUM`, `MOYENNE`… ou ligne « Total », « Sous-total », « Summe »…, juste dessous ou après une ligne vide) ; un volet déjà figé n'est jamais changé. « Compléter » se défait d'un seul Ctrl+Z, « Non merci » ne le repropose plus pour ce tableau (moteur : `varium-calc/src/complete.rs`).
- **Le total qui se nomme** (même réglage) : sous une ligne de total, un bandeau propose les petites lignes qui la suivent presque toujours. Sous un total hors taxe (colonne « Montant HT », « Net », « Netto », « Imponibile »… ou ligne « Total HT ») : **TVA** et **Total TTC**, le taux écrit dans sa propre cellule (20 % en France, 19 % en Allemagne, 21 % en Espagne, 22 % en Italie, 23 % au Portugal) pour le changer d'un geste. Avec une colonne « Payé », « Acompte », « Réglé »… : **Reste à payer** (sur le TTC s'il vient d'être ajouté). Avec une colonne « Prévu » (ou « Budget ») et une colonne « Réel » : **Écart**. Les mots écrits suivent la langue du tableau (« VAT », « MwSt. », « Balance due », « Scostamento »…). Rien n'est proposé si le tableau a déjà sa colonne de TVA ou de TTC, ou si quelque chose est déjà écrit sous le total ; « Ajouter » se défait d'un seul Ctrl+Z (moteur : `varium-calc/src/nomme.rs`).
- **La facture qui se numérote** : dans un classeur de factures, Varium reconnaît la cellule « N° de facture » (« Facture n° », « Invoice No. », « Número de factura », « Rechnungsnummer », « Numero fattura », « Número da fatura », ou « N° » seul sous un titre « Facture »). Chaque enregistrement retient le numéro ; quand on ouvre le modèle ou une ancienne facture pour en faire une nouvelle, un bandeau propose **le numéro suivant** du dernier classeur enregistré, zéros gardés (`FAC-2026-014` → `FAC-2026-015`, `099` → `100`), qui repart à 1 quand l'année change (`FAC-2027-001`), et **la date du jour** à la place d'un `=AUJOURDHUI()` qui changerait à chaque réouverture (l'échéance suit). Un numéro qui a déjà servi dans un autre classeur est signalé (« ⚠ Le n° FAC-2026-014 a déjà servi : « Facture Dupont », enregistré le 12/12/2026 »). Une ancienne facture rouverte depuis son propre fichier ne dit rien ; « Prendre le n° … » se défait d'un seul Ctrl+Z (moteur : `varium-calc/src/numero.rs`).
- **Le total suit la liste** (Affichage → Le total suit la liste, activé par défaut) : tapez un nombre juste sous la fin d'une colonne dont le total est placé plus bas — dans une ligne vide ou une ligne insérée au-dessus du total — et la plage du total s'agrandit toute seule (`=SOMME(B2:B40)` devient `=SOMME(B2:B41)`). Un message le signale, et Ctrl+Z annule la saisie et le prolongement d'un coup. Même chose pour un total à droite d'une ligne. Varium reste prudent : seule la première formule sous la saisie, dont une plage d'une colonne s'arrête juste avant, est prolongée ; un texte, une formule ou une valeur corrigée ne déclenchent rien. Cela marche aussi quand on **colle** plusieurs lignes au bout de la liste ou qu'on **recopie vers le bas** (Ctrl+D) jusqu'au total : le total est prolongé si toutes les valeurs qu'il oubliait viennent d'être collées. Et le total suit aussi l'**intitulé** : insérez une ligne juste sous l'en-tête de la colonne et tapez-y un montant, la plage du total remonte d'elle-même (`=SOMME(B3:B40)` devient `=SOMME(B2:B40)`) — sauf si le nombre ressemble à une année sous un titre, ou si le total oubliait déjà autre chose.
- **Relire le diaporama** (Présentation, Diapositive → Relire le diaporama…) : avant de présenter, Varium signale les diapositives vides, le texte qui ne tient pas dans sa zone ou qui a dû être trop réduit (mesuré exactement comme dans le PDF), les images introuvables, les objets posés hors de la diapositive, les champs `{{…}}` sans valeur, les réponses de quiz vides et les fautes d'orthographe (dictionnaire de la langue de l'interface) ; il conseille aussi sur les titres absents ou en double, les murs de texte et les notes oubliées. Un clic mène à la diapositive ; une diapositive vide se supprime et un objet perdu se ramène en un clic (Ctrl+Z annule).
- **Répétition générale** (Présentation, Diapositive → Répétition générale, ou le bouton 🎭 de « Relire le diaporama ») : Varium relit le diaporama puis le lance en plein écran en ne s'arrêtant que sur les diapositives signalées. Un bandeau en haut de l'écran dit ce qui ne va pas (« arrêt 2 sur 5 — Le titre ne tient pas, même réduit »), avec **Arrêt précédent**, **Arrêt suivant** et **Corriger** : ce dernier quitte la projection sur la bonne diapositive (l'objet en cause sélectionné) et une petite fenêtre propose **Reprendre la répétition** — Varium relit tout et repart de là. Cochez « Seulement ce qui est à corriger » pour ne pas s'arrêter sur les simples conseils. Les flèches gardent leur rôle habituel, Échap termine.
- **Le trac en moins** (Présentation, après **Répéter le minutage**) : la fenêtre du minutage repère les diapositives où l'on s'attarde (au moins le double de la durée habituelle, en orange) et celles que l'on survole (en bleu ; jamais les titres et sections). Un clic sur **Scinder en deux** envoie la moitié du contenu sur une nouvelle diapositive « (suite) » (deux colonnes deviennent deux diapositives) ; **Fusionner les diapositives 4 et 5** réunit deux diapositives éclair, le titre de la seconde devenant une ligne en gras. Le minutage suit, et Ctrl+Z annule.
- **Le fil rouge** (Présentation, mode présentateur, après **Répéter le minutage**) : sous le chronomètre, une fine barre compare le temps écoulé au minutage répété, avec un repère par diapositive et un trait à l'endroit où l'on devrait en être. Un message doux dit « À l'heure », « 2 min d'avance : prenez votre temps » ou « 50 s de retard : la diapositive 5 peut être survolée » (les diapositives à venir répétées le plus longtemps, ni titres, ni sections, ni quiz), avec l'heure de fin estimée. La tolérance grandit avec la durée prévue (30 s, ou 2,5 % du total) ; une diapositive non répétée compte pour la durée habituelle. Rien ne s'affiche tant que la moitié des diapositives n'a pas été répétée.
- **La montre au poignet du public** (Présentation, mode présentateur) : le bouton **⏭ Conclure** (touche **C**, aussi en diaporama simple) saute directement à la diapositive de conclusion — début du bloc final « Conclusion », « En résumé », « Questions ? », « Merci »… reconnu dans les six langues, sinon la dernière diapositive de titre ou de section. Quand il ne reste que le temps prévu pour la conclusion (minutage répété), le bouton passe en orange avec un message. À la fin du diaporama, la fenêtre **Diapositives sautées** les liste, enregistre leur PDF (« … - complément.pdf », même thème) et copie un court message prêt à coller dans un courriel.
- **Lisible du fond de la salle ?** (Présentation, Diapositive → Lisible du fond de la salle ?…) : choisissez une salle type (réunion, classe, amphithéâtre) ou indiquez la distance du dernier rang et la largeur de l'écran, et précisez si la lumière reste allumée. Varium mesure chaque texte tel que le PDF le met en page (y compris réduit pour tenir) : la hauteur réelle de ses lettres sur l'écran, la distance jusqu'à laquelle il se lit (une capitale se lit jusqu'à 200 fois sa hauteur) et son contraste une fois délavé par la lumière de la salle. Il annonce « Le plus petit texte se lit jusqu'à 6,5 m », liste les textes à revoir, agrandit ou contraste en un clic le texte d'une forme (Ctrl+Z annule) et montre la diapositive à la taille où le dernier rang la voit. La salle décrite est mémorisée.
- **Plan de salle** (Présentation) : dans « Lisible du fond de la salle ? », **🏟 Adapter le thème à la salle** monte d'un coup la taille du texte du thème (Normale 100 %, Grande 115 %, Très grande 130 %, Immense 150 %) jusqu'au premier cran où tous les titres et contenus se lisent du dernier rang, sans jamais la baisser, et agrandit les formes trop petites (Ctrl+Z annule) ; les textes qui remplissent déjà leur zone sont signalés, à raccourcir ou répartir sur deux diapositives. Une fois la salle décrite, l'éditeur entoure d'orange les formes dont le texte passe sous le seuil du dernier rang et l'inspecteur dit « ⚠ Trop petit pour le dernier rang (7 m) : au moins 3,5 » avec un bouton « Agrandir », au moment même où l'on tape. La taille du texte se choisit aussi à la main sous la liste des thèmes ; elle est enregistrée dans le diaporama et suivie par l'écran, le PDF, l'ODP et le HTML.
- **Poser une question** (Classeur, menu Données, Ctrl+Maj+Q) : écrivez « total des ventes par région », « moyenne de B », « combien de clients » ou « maximum des ventes » ; Varium la traduit en formules (`SOMME`, `MOYENNE`, `NBVAL`, `MAX`, `MIN`, `MEDIANE`, `SOMME.SI`, `MOYENNE.SI`, `NB.SI`), montre le résultat et l'écrit dans un espace libre, sans toucher à vos données. Les colonnes se désignent par leur titre ou leur lettre ; les mots-clés sont compris en français, anglais, espagnol, allemand, italien et portugais.
- **Valeur cible et Solveur** (Classeur, menu Données) : trouver la valeur d'une cellule
  qui donne à une formule le résultat voulu ; maximiser, minimiser ou atteindre une
  valeur sous contraintes (≤, ≥, =, entier, binaire), méthode linéaire (simplexe, rapport
  de sensibilité) ou non linéaire ; garder la solution ou restaurer, Ctrl+Z compris.
- **Feuille de prévision** (Classeur, Données) : à partir d'une série, une nouvelle feuille
  avec la prévision (lissage exponentiel avec saison, `PREVISION.ETS`), ses bornes de
  confiance et un graphique, après un aperçu ; fonctions `PREVISION.LINEAIRE`,
  `TENDANCE`, `CROISSANCE`, `DROITEREG`, `PREVISION.ETS`.
- **Anomalies et doublons** (Classeur, Données) : valeurs aberrantes, erreurs de virgule,
  sauts brutaux, dates dans le désordre et fautes de frappe expliquées en clair (un clic
  mène à la cellule) ; lignes en double (ou presque) et « Supprimer les doublons »
  annulable.
- **Quiz et sondages** (Présentation, Insertion → Quiz / Résultats) : question, 2 à 6
  réponses, bonne réponse et minuteur ; pendant le diaporama, un clic, un appui ou R
  révèle la bonne réponse. Diapositive de résultats en barres ou en nuage de mots,
  remplie de votes ou de réponses collées.
- **GIF animé** (Présentation, Fichier → Exporter) : le diaporama et ses transitions en
  une image animée (hauteur, durées ou minutage répété, couleurs, tramage, boucle), avec
  progression et annulation.
- **Apparence et taille de l'interface** (bouton 🎨 en haut à droite, sur les trois modules) :
  thème automatique (suit le système), clair, sombre, **sépia** (papier chaud, reposant) ou
  **contraste élevé** (noir et blanc, rapport ≥ 7:1, contours épais), et zoom de 80 à 200 %
  pour les gros caractères. Le choix est mémorisé.
- **Typographie française automatique** : « guillemets », apostrophe ’, …, espaces fines
  avant ; : ! ? (désactivable dans Document).
- **PDF natif** : « Exporter → PDF » écrit directement le fichier (sans navigateur), avec la même mise en page que la vue page : polices Liberation **incorporées** (sous-ensemble TrueType, plus une police de secours pour les symboles et les émojis : tout le texte Unicode s'affiche et se copie), flux compressés, texte justifié, titres, listes, tableaux coupés entre pages, **notes de bas de page** en bas de leur page, **formules composées** (fractions, indices, racines, sommes et intégrales avec bornes, matrices), signatures en traits vectoriels, en-tête, pied de page et « Page X sur N », table des matières avec numéros de page et liens vers les titres, plan de signets, liens cliquables (adresses `http`, `https`, `mailto`), métadonnées (titre, auteur, langue, XMP).
- **Exports Pages** : RTF (Pages, TextEdit) et EPUB (livre numérique), en plus de PDF,
  DOCX, ODT, HTML, LaTeX et texte.
- **Sur macOS** : menus dans la barre de l'écran (Varium, Fichier, Édition, Insertion,
  Format, Présentation, Fenêtre, Aide) avec les raccourcis ⌘, À propos, Services,
  Masquer ; `Varium.app` universelle avec son icône. Icône aussi dans `varium.exe` et
  dans le paquet Linux.

**Les champs**

- **Champs globaux** : une valeur saisie met à jour toutes ses occurrences.
  `{{prénom}}` et `{{nom}}` restent toujours distincts, même collés.
- **Codes QR** : `{{qr:https://exemple.fr}}` ou `{{site | qr}}` (Insertion → Code QR…),
  dessinés dans la page et dans tous les exports (PDF vectoriel, HTML en SVG, ODT et DOCX
  en image) ; générés par Varium lui-même (niveau de correction M, versions 1 à 40).
- **Champs typés** : texte, texte long, date (avec calendrier), nombre, montant et
  e-mail, avec validation et format français automatique (`12 500,00 €`,
  `1er mars 2026`).
- **Filtres** : `{{nom | upper}}`, `{{montant | money:usd}}`, `{{date | date:full}}`,
  `{{titre | default:"Madame, Monsieur"}}`, etc.
- **Champs calculés** : `{{= quantité * prix | money}}`, `{{= total * 20%}}`,
  `arrondi(x; 2)`, `min`, `max`, `somme`.
- **Texte conditionnel** : `{{si remise}}…{{sinon}}…{{fin}}`, `{{si non champ}}`,
  `{{si statut = payé}}` ; les blocs s'imbriquent, une directive seule sur sa ligne disparaît avec elle.
- **Date du jour** : `{{aujourdhui}}` se remplit tout seul.
- **Renommer partout** (formules comprises) et **figer** une valeur dans le texte.

**Produire des documents**

- **Modèles** : lettre, facture, devis, attestation, contrat, convocation.
- **Publipostage** : un CSV (Excel, Calc, Google Sheets ; `;`, `,` ou tabulation,
  UTF-8 ou Windows-1252) et Varium produit un document par ligne, dans un seul fichier,
  ou **un fichier par destinataire** (PDF, DOCX ou ODT) dans une archive ZIP, nommé
  d'après un modèle (`{{nom}} {{prénom}}`), avec progression et la liste des lignes
  incomplètes.
- **Numérotation et renvois** : Insertion → Légende… (figure, tableau, équation numérotés),
  Insertion → Renvoi… (« figure 3 », numéro de page, titre), numérotation des titres
  1 / 1.1 / 1.1.1 (inspecteur → Document) ; un clic sur un renvoi dans la vue page mène
  à sa cible.
- **Exports** : ODT (LibreOffice Writer), DOCX (Word), PDF par l'impression, HTML,
  LaTeX, texte, modèle brut, projet `.varium.json`.
- **Formules LaTeX** : `$…$` en ligne, `$$…$$` centrées.
- **Sauvegarde automatique** (fichier local sur le bureau, stockage de l'application) et **fenêtre étroite** avec des onglets Texte, Champs et Pages.

## Organisation (workspace Cargo)

| Paquet | Rôle |
|---|---|
| [`crates/varium-core`](crates/varium-core) | Moteur pur, sans interface : analyse, champs calculés, mise en forme, mise en page, exports (HTML, LaTeX, texte, ODT, DOCX), publipostage CSV, format de projet. |
| [`crates/varium`](crates/varium) | Application de bureau egui/eframe. |

## Démarrer

```sh
# Application de bureau
cargo run -p varium --release

# Tests et vérifications
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Sous Linux, la version de bureau a besoin des bibliothèques système habituelles
(`libxkbcommon-x11`, `libwayland`, un pilote Vulkan ou OpenGL).

## iPad

Varium est aussi une **application iPadOS native** (le même code Rust, egui sur Metal),
distribuée par **TestFlight** : les trois modules dans une fenêtre, toutes les orientations,
Split View et Stage Manager, clavier matériel et raccourcis ⌘, documents ouverts sur place
depuis Fichiers ou « Ouvrir dans Varium » (Mail, AirDrop), exports par la feuille de partage,
impression, lecture à voix haute avec les voix d'iPadOS. Le code propre à l'iPad est dans
[`crates/varium/src/ios`](crates/varium/src/ios) ; l'empaquetage, la signature et l'envoi sur
TestFlight depuis GitHub Actions sont décrits pas à pas dans
[`packaging/ios/README.md`](packaging/ios/README.md).

```sh
# Sur un Mac avec Xcode : simulateur d'iPad (sans signature)
packaging/ios/build.sh simulateur
xcrun simctl install booted dist/ios/Varium.app
xcrun simctl launch booted io.github.maxlestage.varium
```

## Fusion et déploiement automatiques

Chaque push sur une branche lance la CI (`.github/workflows/ci.yml`). Quand tout est vert,
la branche est **fusionnée automatiquement dans `master`**, puis `master` est déployé : le
site de présentation sur GitHub Pages, et le serveur du site sur
Heroku quand il est configuré. Les branches nommées `wip/...` ne sont jamais fusionnées :
c'est la place des travaux en cours.

## Site de présentation

Le dossier [`site/`](site) contient le site de présentation de Varium (accueil, syntaxe,
exemple), écrit avec [Paquets](https://github.com/maxlestage/Paquets). Il est publié sur
GitHub Pages : **<https://maxlestage.github.io/VARIUM/>**.

`cd site && cargo run --release`, puis <http://localhost:3000> : le serveur, avec la démo
interactive et l'API de rendu. `cargo run --release -- export dist` écrit le site en
fichiers statiques : voir [`site/README.md`](site/README.md#export-statique-github-pages).
Déploiement du serveur (Heroku, Docker) : voir
[`site/README.md`](site/README.md#déployer-le-serveur).

[![Deploy to Heroku](https://www.herokucdn.com/deploy/button.svg)](https://heroku.com/deploy?template=https://github.com/maxlestage/varium)


### Site installable (PWA)

Le site de présentation s'installe comme une application (Chrome, Edge, Safari « Sur l'écran d'accueil », Android) et reste lisible hors ligne :

- un manifeste par langue (`/{langue}/manifest.webmanifest`) : nom, description, raccourcis (Télécharger, Syntaxe, Essayer) et captures dans la langue ;
- un service worker (`/sw.js`) qui garde les 24 pages, la feuille de style et les icônes ;
- les icônes : favicon SVG et ICO, PNG de 16 à 512 px, icônes adaptatives Android, icône Apple, masque Safari ;
- le partage : image 1200 × 630 par langue (Open Graph, Twitter), bouton de partage natif, « Copier le lien », liens e-mail, WhatsApp, Telegram, X, Bluesky, LinkedIn, Facebook et Reddit, et « Installer le site » quand le navigateur le propose.

Le tout suit le chemin de base (`/VARIUM` sur GitHub Pages) et n'utilise aucun script en ligne (`public/pwa.js`). Ce n'est pas une version web de l'application : Varium reste une application de bureau.

## Syntaxe

| Écriture | Effet |
|---|---|
| `{{nom}}` | variable |
| `{{ nom \| upper \| trim }}` | variable + filtres chaînés |
| `{{montant \| money}}` | montant en euros (`money:usd`, `money:gbp`, `money:chf`…) |
| `{{date \| date}}` | `15 mars 2026` (`date:full`, `date:short`) |
| `{{x \| number:2}}` | `3,14` |
| `{{t \| default:"texte"}}` | valeur par défaut si le champ est vide |
| `\{{nom}}` | accolades littérales |
| `$E = mc^2$`, `$$ \sum_i x_i $$` | formules LaTeX, composées dans la page et le PDF (MathML en HTML/EPUB/ODT, formules Word en DOCX) |
| `\$` | dollar littéral |
| `{{= quantité * prix \| money}}` | champ calculé (`+ - * / ( )`, `20%`, `arrondi(x; 2)`, `min`, `max`, `somme`) |
| `{{si champ}}…{{sinon}}…{{fin}}` | texte conditionnel (champ renseigné, `si non`, `=`, `!=`) |
| `{{aujourdhui}}` | date du jour |
| `{{qr:https://exemple.fr}}` | code QR du texte (sur sa propre ligne) |
| `{{site \| qr}}` | code QR de la valeur d'un champ |
| `[texte](https://exemple.fr)` | lien (aussi `mailto:`, `www.`) |
| `# Titre`, `## Sous-titre`, `### Titre 3` | titres |
| `**gras**`, `*italique*`, `__souligné__`, `~~barré~~` | caractères |
| `- élément`, `1. élément` | listes (2 espaces de retrait par niveau) |
| `> citation` | citation |
| `-> centré <-`, `-> à droite ->` | alignement |
| `\| a \| b \|` puis `\|---\|---:\|` | tableau, en-tête et alignement des colonnes |
| `---` | ligne horizontale |
| `\newpage` | saut de page |
| `{: retrait=1cm alinéa=5mm interligne=1,5 avant=6pt après=6pt} texte` | mise en forme du paragraphe : retraits (`retrait=`, `droite=`, `alinéa=` négatif pour un retrait suspendu ; cm par défaut, aussi `mm`, `pt`, `in`), interligne (`simple`, `1,15`, `1,5`, `double`, `exact:14pt`), espaces avant et après (pt), `couleur=`, `surlignage=` ; se combine avec `#`, `-`, `->` |
| `{: interligne=double}` seul sur sa ligne, puis `{:}` | la même mise en forme pour tous les paragraphes suivants, puis retour à la normale |
| `{couleur:rouge}texte{/}`, `{surlignage:vert}texte{/}`, `==surligné==` | couleur du texte et surlignage (noir, gris, rouge, orange, jaune, vert, turquoise, cyan, bleu, violet, magenta, rose, marron ou `#rrggbb`) |
| `\sommaire` | table des matières : titres, points de conduite, numéros de page, liens |
| `texte[^1]` puis `[^1]: la note`, `^[note en ligne]`, `\note{texte}` | notes de bas de page numérotées, en bas de la page de leur appel (vraies notes en ODT et DOCX, notes de fin en HTML et EPUB) |
| `{{signature}}`, `{{signature:nom}}` | signature manuscrite (Insertion → Signature…) |
| `\*`, `\_`, `\~`, `\|`, `\#`, `\>`, `\=`, `\{` | caractère littéral |
| `{++ajout++}`, `{--retrait--}` | modification suivie (absente des exports : version finale) |
| `{~~ancien~>nouveau~~}` | remplacement proposé |
| `{==passage==}{>>remarque<<}`, `{>>remarque<<}` | commentaire (« auteur · date : remarque ») |
| `Plan du site {#fig:plan}`, `Tarifs {#tab:prix}` | légende numérotée automatiquement : « Figure 1 : Plan du site », « Tableau 1 : Tarifs » (genres `fig`, `tab`, `eq`, `sec`) |
| `$$ E = mc^2 $$ {#eq:energie}` | équation numérotée « (1) » |
| `# Introduction {#sec:intro}` | titre repérable ; numéroté (`1.2 Introduction`) avec le réglage « Numérotation des titres » (inspecteur → Document : `1`, `1.1` ou `1.1.1`) |
| `{@fig:plan}`, `{@Fig:plan}` | renvoi : « figure 1 » (« Figure 1 » en début de phrase), lien cliquable dans la vue page, le PDF, l'HTML, l'ODT et le DOCX |
| `{@fig:plan\|page}`, `{@fig:plan\|num}`, `{@fig:plan\|titre}` | « page 3 » (vrai numéro de page ; champ de renvoi en ODT et DOCX), le numéro seul, le texte de la légende |
