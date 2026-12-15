# Feuille de route de Varium

Objectif : un logiciel très robuste, le plus proche possible de LibreOffice Writer.
Règles : pas de version web, jamais de push sur master, `.varium.json` toujours rétro-compatible.

## 1. Robustesse
- [x] Tests de fuzz déterministes du moteur (`crates/varium-core/tests/robustesse.rs`) : analyse, rendu, formules, CSV, exports, projets corrompus, entrées très longues — « Robustesse : fuzz, profondeur des formules, parseur linéaire »
- [x] Formules très imbriquées refusées proprement (plus de dépassement de pile) — idem
- [x] Parseur linéaire sur les `{{` non fermés (était quadratique) — idem
- [x] Fuzz côté application de editor.rs (sélections hors texte ou inversées, Unicode, marques) : corrige `char_of` (octet hors frontière) et `set_line_style` sur `-> <-` — « Robustesse : fuzz de l'éditeur »
- [x] Fuzz de pageview.rs (pagination : marges plus grandes que la page, tailles de police 1–400 pt, interlignes et zooms extrêmes, Unicode, tableaux, sauts de page ; positions finies, jamais de boucle infinie) — « Robustesse : fuzz de la pagination »
- [x] Revue des `unwrap`/`expect` hors tests : pagination (pageview.rs), tableaux et échappements (doc.rs), graphique du Classeur remplacés par du code sans panique ; test `tableaux_et_echappements_limites_ne_paniquent_pas` — « Robustesse : suppression des unwrap hors tests »
  (reste `expect` de `Project::to_json`, infaillible : types à clés texte)
- [x] Récupération d'un projet corrompu (`Project::recuperer` : JSON tronqué, champs mal typés, version future ; sinon ouverture du texte brut ; le fichier d'origine n'est pas écrasé) — « Robustesse : récupération d'un projet corrompu »
- [x] Test de rétro-compatibilité des projets v1 : existe déjà (`projets_v1_toujours_lisibles`, tests/engine.rs)

## 2. Fichiers comme Writer
- [x] Ctrl+S réécrit le fichier ouvert, Ctrl+Maj+S « Enregistrer sous » — « Fichiers comme Writer : Ctrl+S, Enregistrer sous, récents, confirmation »
- [x] Indicateur de modifications non enregistrées dans le titre — « Fichiers comme Writer : Ctrl+S, Enregistrer sous, récents, confirmation »
- [x] Confirmation avant fermeture / ouverture d'un autre document — « Fichiers comme Writer : Ctrl+S, Enregistrer sous, récents, confirmation »
- [x] Documents récents — « Fichiers comme Writer : Ctrl+S, Enregistrer sous, récents, confirmation »
- [x] Sauvegarde de secours automatique sur disque (`.nom.varium-secours` à côté du document, ou dossier de données ; restauration proposée à l'ouverture/au démarrage ; secours.rs) — « Sauvegarde de secours automatique »
- [x] Test d'intégration de l'état « modifié » de l'application (logique is_dirty/guard hors egui ; `files.rs` : `Snapshot::differe`, `garder`, `apres_confirmation`)
- [x] Restaurer le fichier courant au redémarrage (`Prefs::dernier_fichier`, `files::lire_projet` ; Ctrl+S réécrit le même fichier, « modifié » si l'état restauré diffère du disque) — « Restaurer le fichier courant au redémarrage »

## 3. Distribution
- [x] Workflow de release (binaires Linux, macOS, Windows à chaque tag) — « Binaires à télécharger pour Windows, macOS et Linux (version 0.2.0) »
- [x] Page /installer/ du site avec les liens de téléchargement — idem

## 4. Export PDF natif (en-tête, pied de page, numéros de page)
- [x] PDF natif sans dépendance (`pdf.rs`) : césure, justification, titres, listes, citations, tableaux, filets, sauts de page, en-tête/pied/« Page X sur N » par document, métriques Liberation — « Export PDF natif »
- [x] Incorporer les polices Liberation (sous-ensemble TrueType, `police.rs`) et des polices de secours (symboles, émojis) : Unicode complet, ToUnicode, `.notdef` visible pour l'inconnu — « Mise en page commune, PDF Unicode »
- [x] Compression Flate des flux ; formules `$…$` et `$$…$$` composées (`formule.rs` : fractions, indices, racines, grands opérateurs, matrices ; MathML en HTML/EPUB/ODT, OMML en DOCX) ; métadonnées titre/auteur/langue et XMP — idem
- [x] Signets (plan des titres, imbriqués par niveau) dans le PDF — « PDF : signets des titres »
- [x] Liens cliquables dans le PDF (adresses http, https, mailto détectées dans le texte, annotations /Link ; une adresse coupée sur deux lignes n’est cliquable que sur son début) — « PDF : liens cliquables »

## 5. Proche de Writer
- [x] Texte conditionnel `{{si champ}}…{{sinon}}…{{fin}}` (conditions.rs) — « Texte conditionnel »
- [x] Table des matières `\sommaire` (liste des titres, sans numéros de page) — « Table des matières »
- [x] Numéros de page dans la table des matières : points de conduite et liens (vue page, PDF), vrais index ODT et champ TOC DOCX — « Mise en page commune » (`mise_en_page.rs`, partagée par la vue page et le PDF)
- [x] Notes `\note{texte}` numérotées `[n]`, rassemblées en fin de document (champs et gras acceptés ; non fermée = texte) — « Notes numérotées »
- [x] Vraies notes de bas de page `[^1]`, `^[…]`, `\note{…}` en bas de la page de leur appel (place réservée), `text:note` en ODT, `footnotes.xml` en DOCX, notes de fin en HTML/EPUB — idem
- [x] Retraits, couleurs/surlignage, interligne et espacements par paragraphe (`{: …}`, `{couleur:…}…{/}`, `==…==`), inspecteur Format → Paragraphe — idem
- [x] Import .odt / .docx (`import.rs`, `import_odt.rs`, `import_docx.rs`)
- [x] Détection des doubles espaces / correcteur orthographique

## 6. Performance : cache de rendu et de pagination pour les longs documents
- [x] Mise en page en cache par paragraphe (clé : contenu et mise en forme) et document préparé gardé tant qu'il ne change pas ; test de 300 pages sous budget en mode optimisé (`longs_documents_rapides`)

## 7. Accessibilité et ergonomie : clavier, info-bulles, messages d'erreur en français

## 8. Site et README à jour avec chaque fonction livrée

## 9. Comme Pages et natif sur Mac
- [x] Inspecteur Format / Document / Champs / Plan, galerie de modèles au premier lancement — « Varium façon Pages, et natif sur Mac »
- [x] Menus natifs macOS (muda), raccourcis ⌘, plein écran, mode concentration — idem
- [x] Typographie française automatique, exports RTF et EPUB — idem
- [x] Icône de l'application (Dock, .icns, varium.exe, Linux) et job CI macOS — idem
- [x] Ouvrir un document par double-clic dans le Finder (gestionnaire « open documents » via objc2, types de documents dans Info.plist) — version 0.7.0, à valider sur un vrai Mac
- [x] Barre de titre unifiée façon macOS — version 0.7.0, à valider sur un vrai Mac
- [x] Vignettes des pages dans la barre latérale (comme Pages), page courante entourée, clic pour y aller — idem
- [x] Commentaires et suivi des modifications (CriticMarkup, `critic.rs`)

## 10. Suite bureautique et langues
- [x] Module Classeur (varium-calc + calc_ui) : formules FR/EN, feuilles, formats, tri, recopie, graphiques, XLSX/ODS/CSV
- [x] Module Présentation (varium-slides + slides_ui) : dispositions, thèmes, transitions, notes, diaporama plein écran, PDF/ODP/HTML
- [x] Langue du document : formats, typographie, révision, aide par langue
- [x] Site traduit (fr, en, es, de, it, pt)
- [x] Révision de l'écriture par langue (espaces, ponctuation, majuscules, accords a/an, ¿ ¡) — version 0.4.0
- [x] Classeur : mise en forme conditionnelle, figer les volets, import XLSX/ODS, plus de types de graphiques — version 0.5.0
- [x] Présentation : images, formes, mode présentateur sur deuxième écran, import ODP/PPTX — version 0.5.0
- [x] Dictionnaires orthographiques (Hunspell) par langue : installés, importés ou téléchargés — version 0.5.0
- [x] Interface traduite en six langues (choix automatique ou manuel, sans redémarrer) — version 0.5.0
- [x] Menus natifs macOS pour le Classeur et la Présentation (à valider sur un vrai Mac) — version 0.5.0
- [x] Classeur : couleurs de thème à l'import XLSX, hauteur de ligne variable — version 0.7.0
- [x] Présentation : rotations, dégradés, couleurs de thème et tableaux à l'import PPTX — version 0.7.0
- [x] Messages du moteur (remarques de révision, erreurs de formule, erreurs d'import) traduits — version 0.7.0

## 11. Faciliter la vie des utilisateurs
- [x] Palette de commandes (Ctrl+K / ⌘K) sur les trois modules, aide-mémoire des raccourcis (F1) — version 0.6.0
- [x] Centre de démarrage (modèles, fichiers récents, astuces), glisser-déposer qui ouvre le bon module — version 0.6.0
- [x] Conversions en un clic : document → présentation, classeur → tableau ou champs du document — version 0.6.0
- [x] Classeur : remplissage instantané (Ctrl+E), saisie semi-automatique, collage intelligent, analyse rapide, filtres, assistant de formule, formules expliquées en clair — version 0.6.0
- [x] Documents : historique des versions avec différences, mode concentration et objectif de mots, lisibilité par langue, collage intelligent (HTML, Markdown, tableaux), liens `[texte](url)`, codes QR `{{qr:…}}`, remplir comme un formulaire, correction automatique — version 0.6.0
- [x] Présentation : Embellir et Harmoniser, mode plan, présentation depuis un texte ou un e-mail, répétition minutée et avance automatique, pointeur laser, stylo, zoom, grille, polycopiés PDF et export PNG — version 0.6.0
- [x] Modèles intelligents qui posent les questions puis remplissent le document (`modele.rs`, `lettres.rs`)
- [x] Détection automatique des champs dans un document existant (dates, montants, e-mails, téléphones, noms répétés ; `detection.rs`, Outils → Détecter les champs…) — « Détecter les champs »
- [x] Classeur : « Poser une question » en langage simple (`question.rs`, Données → Poser une question…, Ctrl+Maj+Q ; total, moyenne, nombre, max, min, médiane, par groupe) — « Poser une question »
- [x] Classeur : tableau croisé dynamique en glisser-déposer — version 0.7.0
- [x] Signature manuscrite dessinée à la souris (`signature.rs`, Insertion → Signature…) — idem
- [x] Lecture à voix haute (synthèse vocale du système ; `doc_voix.rs`)
- [x] Présentation : album depuis un dossier d'images, mode kiosque en boucle, QR code de la présentation — version 0.7.0
- [x] Thèmes d'interface (automatique, clair, sombre, sépia, contraste élevé) et zoom de l'interface (`apparence.rs`, bouton 🎨) — « Apparence de l'interface »
- [x] Ouvrir .docx/.odt dans Documents
- [x] « Découper en modèle » — à partir d'un document détecté, enregistrer le modèle (champs vides + questions) dans la galerie de modèles, et proposer d'en refaire un nouveau en répondant aux questions
- [x] Idée : « Apparence selon l'heure » — bascule automatique en sépia/sombre le soir, et thème par module mémorisé — version 0.7.0
- [x] Détection des champs à la volée — un petit badge « 3 champs possibles » dans la barre d'état quand on colle un document contenant dates et montants
- [x] Idée : « Poser une question » par période, graphique du résultat, questions fréquentes — version 0.7.0
- [x] Site optimisé pour l'iPad : écrans de lancement, marges sûres, cibles tactiles, mise en page tablette, carte iPad sur la page d'installation — version 0.8.0
- [x] Site installable (PWA) : manifestes par langue, hors ligne, icônes, favicon, partage, images sociales
- [x] Export « prêt à envoyer » : contrôle avant envoi (champs vides, révision en attente) et PDF au nom de fichier propre (`envoi.rs`, Fichier → Prêt à envoyer…)
- [x] « Prêt à envoyer » étendu au courriel — objet tiré du titre, message dans la langue du document (salutation, résumé par le premier vrai paragraphe, pièce jointe annoncée, formule de politesse, nom de l'auteur), destinataire deviné depuis les champs « courriel / e-mail » en écartant l'expéditeur, messagerie ouverte après l'export (PDF joint par `xdg-email` sous Linux, montré dans le Finder ou l'Explorateur ailleurs), « Copier le message » pour les webmails (`envoi::courriel`, `envoi::mailto`, `doc_envoi.rs`) — « Documents : prêt à envoyer par courriel »
- [x] « Relance automatique » — factures et devis reconnus à l'envoi (six langues : titre, en-tête, champs), numéro, client, montant (y compris le « Total TTC » calculé par formule) et champs retenus ; quinze jours plus tard l'accueil propose « Relancer Marc pour le devis n° 3 ? », courriel de relance rédigé dans la langue du document, lettre « Relance de facture » pré-remplie, réglé / rappeler dans 7 jours (`varium-core/src/relance.rs`, Fichier → Relances…) — « Documents : relance automatique des factures et devis »
- [x] « Relance graduée » — courtoise, puis ferme (date de la relance précédente, date limite à huit jours, pénalités de retard et indemnité forfaitaire de 40 € avec la loi de chaque pays), puis dernier avis avant mise en demeure (dates des relances, paiement échelonné proposé) ; devis : « toujours d'actualité ? » puis classement poli sans suite ; ton proposé modifiable d'un clic, nouvelle lettre type « Mise en demeure de payer » remplie au dernier avis, dates des relances retenues (`relance::Ton`, `relance::ton`, `Envoi::relances_le`, `lettres::MISE_EN_DEMEURE_DE_PAYER`) — « Documents : relance graduée »
- [ ] Idée : « Facture réglée » proposé tout seul quand on ouvre un relevé bancaire CSV dans le Classeur où apparaît le montant exact d'une facture suivie (et le nom du client dans le libellé)
- [x] « Le bon moment pour relancer » — date de chaque règlement retenue, délai habituel par client (médiane des six derniers règlements, au moins deux, même adresse sinon même nom, factures et devis à part), premier rappel calé sur ce délai plus trois jours (entre une semaine et deux mois et demi), « 💡 Marc règle d'habitude en 31 jours » dans le suivi, « réglé le …, en 32 jours » dans la liste, et à l'accueil « ⏳ … : pas d'inquiétude pour la facture n° 3 avant le 4 janvier » (`relance::habitude`, `sans_inquietude`, `Envoi::regle_le`) — « Documents : le bon moment pour relancer »
- [x] « Réglée quand ? » — Aujourd'hui / Hier / Il y a une semaine / calendrier au moment de « Facture réglée », date bornée entre l'envoi et aujourd'hui (`Envoi::regler_le`) — « Documents : réglée quand ? et le client qui ralentit »
- [x] « Le client qui ralentit » — retard inhabituel (attente ≥ double du délai habituel, et une semaine de plus) et délais qui s'allongent (trois derniers règlements croissants, +50 % et +7 jours), alerte à l'accueil et dans le suivi avec le conseil d'appeler (`relance::retard_inhabituel`, `relance::ralentit`) — idem
- [x] « Relevé de compte client » — depuis le suivi, un clic ouvre le relevé de toutes les factures d'un client (même adresse, sinon même nom ; devis exclus) : réglées avec leur date, en attente avec leur ancienneté et leurs relances, total facturé, déjà réglé et reste à payer, demande du solde à huit jours ou remerciement, dans la langue des factures (six langues), textes du client protégés (`varium-core/src/releve.rs`, Fichier → Relances… → 📄 Relevé de compte) — « Documents : relevé de compte client »
- [x] « Relevé qui part tout seul » — à la relance ferme et au dernier avis, quand le client a au moins deux factures en attente, « 📎 Joindre le relevé de compte » coché d'office : phrase d'annonce dans la langue de la facture (six langues) avant la formule de politesse, relevé enregistré en PDF à côté de la facture et joint au courriel (`releve::a_joindre`, `Releve::annoncer`) — « Documents : le relevé qui part tout seul »
- [x] « Un seul virement, une seule ligne » — « Facture réglée » demande le montant reçu quand le client a d'autres factures en attente (« Cette facture » / « Tout le solde » en un clic) ; tout le solde, les plus anciennes d'abord ou la seule combinaison exacte qui comprend la facture sont reconnus, et toutes sont marquées réglées à la même date (case cochée d'office) ; montant sans correspondance signalé, aucune supposition en cas de doute (`releve::reglement_recu`, `releve::montant_saisi`, `releve::solde_en_attente`) — « Documents : un seul virement, une seule ligne »
- [x] « Le virement qui ne tombe pas juste » — montant reçu demandé pour toute facture ; s'il manque quelque chose, « Règlement partiel » (facture suivie pour le reste, relance et lettre qui remercient pour l'acompte et réclament le reste exact, six langues) ou « Écart accepté » (frais bancaires, escompte ; choisi d'office pour un petit écart) ; relevé de compte, solde et virements groupés calculés sur les restes dus, trop-perçu signalé, anciens suivis lisibles (`Envoi::encaisser`, `releve::manque`) — « Documents : le virement qui ne tombe pas juste »
- [ ] Idée : « L'échéancier proposé » — quand un client a déjà réglé une facture en plusieurs fois, proposer à la relance suivante un échéancier tout prêt (trois mensualités datées, montants arrondis, dernière ajustée au centime) joint au courriel, et suivre chaque échéance comme une petite facture
- [x] « Le client de l'année » — bilan des factures suivies par client et par année (facturé, réglé, reste, délai moyen), meilleur payeur, clients à surveiller (45 jours d'attente, délais qui s'allongent) avec relevé et suivi en un clic, plus fidèles avec lettre ou courriel de remerciement dans la langue de leurs factures (six langues, vœux de fêtes ou de bonne année) ; proposé à l'accueil du 15 décembre à fin janvier (`varium-core/src/bilan.rs`, Fichier → Bilan de l'année…) — « Documents : le client de l'année »
- [ ] Idée : « Les vœux en un clic » — en décembre, une carte de vœux pour tous les clients de l'année à la fois (publipostage depuis le suivi : nom, langue et adresse de chacun), un PDF par client et les courriels préparés, avec une phrase personnalisée selon l'année passée ensemble
- [x] « Le classeur se relit » — contrôle avant envoi du Classeur (`relecture.rs`, Données → Relire le classeur… : erreurs, nombres en texte, formules incohérentes, valeurs tapées, lignes en double)
- [x] « Corriger en un clic » dans Relire le classeur — nombres-texte convertis, formule attendue recopiée, lignes en double supprimées (sauf si des formules s'y réfèrent), « Tout corriger » annulable en une étape (`Workbook::corriger`, `corriger_tout`) — « Relire le classeur : corriger en un clic »
- [x] « Le classeur se relit tout seul » — relecture discrète après chaque modification (une fois la saisie calmée), pastille « 2 points à vérifier » dans la barre d'état, soulignement ondulé des cellules et info-bulle au survol (`Workbook::relecture_discrete`, `cellules_signalees`, `generation` ; Affichage → Le classeur se relit tout seul) — « Classeur : le classeur se relit tout seul »
- [x] « Pourquoi cette valeur a changé ? » — repère pris à l'ouverture, remontée des antécédents de formule en formule et entre feuilles, causes (valeurs retapées, formules réécrites, cellules vidées ou remplies) et étapes du calcul avec ancienne → nouvelle valeur et écart, encadrement dans la grille, « Repartir d'ici » (`varium-calc/src/pourquoi.rs`, Données → Pourquoi cette valeur a changé ?…) — « Classeur : pourquoi cette valeur a changé ? »
- [x] « Qui dépend de moi ? » — dépendants jusqu'aux totaux (de feuille en feuille), libellés tirés des intitulés (« Solde · Décembre »), valeur essayée simulée sur une copie avec ancienne → nouvelle valeur, « Appliquer » annulable, aperçu en direct dans la barre d'état pendant la saisie, encadrement dans la grille (`varium-calc/src/impact.rs`, Données → Qui dépend de moi ?…) — « Classeur : qui dépend de moi ? »
- [x] « Garde-fou des totaux » — règle épinglée sur une cellule (jamais négatif, au moins, au plus, entre, toujours égal à 100 %…), alerte dans la barre d'état pendant la saisie avant de valider (simulation de « Qui dépend de moi ? », de feuille en feuille), coin bleu/rouge dans la grille, info-bulle, pastille des garde-fous franchis, enregistrés avec le classeur et déplacés avec les lignes et colonnes (`garde.rs`, `calc_garde.rs`) — « Classeur : garde-fou des totaux »
- [x] « Garde-fou deviné » — soldes positifs (six langues), parts à 100 % (pourcentages ou intitulé « % »), totaux plafonnés par une cellule « Plafond » voisine, seulement des règles respectées en ce moment ; pastille « 💡 3 garde-fous suggérés » tant que le classeur n'en a aucun, « Épingler » ou « Tout épingler » en une étape d'annulation (`varium-calc/src/deviner.rs`, Données → Garde-fous suggérés…) — « Classeur : garde-fous suggérés »
- [ ] Idée : « Garde-fou qui apprend » — quand on corrige une saisie juste après qu'une alerte de garde-fou l'a signalée, retenir la plage réellement tolérée (« ce solde descend parfois à −50 € en fin de mois ») et proposer d'ajuster la règle (« au moins −50 € ») plutôt que de prévenir à chaque fois
- [x] Classeur : références à des colonnes ou lignes entières (`A:A`, `$B:$C`, `1:1`, `'Feuille 1'!C:C`) — calcul borné à la zone utilisée, recopie, insertions et suppressions, renommage de feuille, XLSX et ODS gardent `A:A` (`refs.rs`, `lexer.rs`, `rewrite.rs`) — « Classeur : colonnes et lignes entières »
- [x] « Le total suit la liste » — un nombre tapé juste sous la fin d'une liste (ligne vide ou ligne insérée au-dessus du total) prolonge la plage du total placé dessous (ou à droite), avec message et annulation en une étape ; règles prudentes (première formule rencontrée, plage d'une colonne qui s'arrête juste avant, saisie numérique dans une cellule vide) (`varium-calc/src/suit.rs`, Affichage → Le total suit la liste) — « Classeur : le total suit la liste »
- [x] « Le total suit aussi les collages » — coller plusieurs lignes au bout d'une liste ou recopier vers le bas jusqu'au total prolonge de même ; et « Relire le classeur » (y compris la relecture discrète) signale un total dont la plage s'arrête avant les dernières valeurs de sa colonne (« B6 : ce total ne compte pas B5 »), valeurs oubliées soulignées, « Corriger » prolonge la plage (`Workbook::totaux_incomplets`, `prolonger_totaux_vers`, `Remarque::TotalIncomplet`) — « Classeur : totaux qui oublient la fin de leur liste »
- [x] « Le total qui ne compte pas tout » — la relecture repère aussi un total dont la plage commence trop bas (valeurs sous l'intitulé en texte, une année sous un titre restant un intitulé) ou une somme en chaîne qui saute une ligne (`=B2+B3+B5`, mais `=B2+B4+B6` respecté) ; « Compléter le total » corrige, et un collage en tête de liste prolonge aussi (`PlaceOubli`, `total_en_chaine`) — « Classeur : le total qui ne compte pas tout »
- [x] « Le total qui se trompe de ligne » — la relecture (et la relecture discrète) repère un total de ligne (`=SOMME(B7:D7)` en E8) ou de colonne qui compte la ligne ou la colonne d'à côté, au milieu de voisins de même forme qui comptent chacun la leur (majorité stricte d'au moins deux, bonne ligne non vide, une colonne « valeur précédente » respectée, aucun modèle signalé) ; remarque plus précise que « formule incohérente », « Corriger » ramène la formule sur sa ligne (`varium-calc/src/decale.rs`, `Remarque::TotalDecale`) — « Classeur : le total qui se trompe de ligne »
- [x] « Le total suit aussi l'intitulé » — un nombre tapé dans la case vide juste sous l'intitulé d'une liste (ligne insérée en tête) prolonge vers le haut la plage du total placé plus bas, s'il est la seule valeur que ce total oublie ; une année sous un titre reste un intitulé (`Workbook::total_en_tete`) — « Classeur : le total suit aussi l'intitulé »
- [x] « La colonne qui se présente » — intitulé connu tapé en tête de colonne (six langues, sans accents) : format proposé d'un clic (monétaire, date, nombre entier, pourcentage ; « TVA » seule selon les valeurs), formule de la ligne recopiée sur la liste (quantité × prix unitaire, TTC depuis HT et taux ou montant de TVA, TVA depuis HT et taux), arrêt avant la ligne du total, une étape d'annulation (`varium-calc/src/presente.rs`, Affichage → La colonne se présente) — « Classeur : la colonne se présente »
- [x] « Le tableau qui se complète » — au bout d'une liste à intitulés (ou après « La colonne se présente ») : ligne de total proposée d'un clic (sommes des montants, quantités et montants de TVA, moyenne des pourcentages, « Total » en gras au format de la colonne ; ni dates, ni numéros, ni prix unitaires, ni taux de TVA), en-tête figé quand la liste dépasse l'écran ; rien si le total existe déjà (formule d'agrégat sur la colonne ou ligne « Total » dans les six langues), « Non merci » retenu pour la séance (`varium-calc/src/complete.rs`, Affichage → Le tableau se complète) — « Classeur : le tableau se complète »
- [x] « Le total qui se nomme » — sous une ligne de total : TVA (taux du pays dans sa propre cellule) et Total TTC sous un total hors taxe, Reste à payer avec une colonne « Payé » / « Acompte » (sur le TTC s'il vient d'être ajouté), Écart avec « Prévu » et « Réel » ; mots dans la langue du tableau, rien si une colonne de TVA existe ou si le dessous est déjà écrit, proposé aussi juste après « Compléter » (`varium-calc/src/nomme.rs`, `Workbook::suite_du_total`, `nommer_la_suite`) — « Classeur : le total qui se nomme »
- [x] « La facture qui se numérote » — cellule « N° de facture » reconnue (six langues, « N° » seul sous un titre « Facture »), registre des numéros enregistrés, numéro suivant proposé à l'ouverture d'un modèle ou d'une ancienne facture (zéros gardés, compteur remis à 1 au changement d'année), date du jour figée à la place de `=AUJOURDHUI()`, numéro déjà servi signalé avec le classeur et la date (`numero.rs`, `calc_numero.rs`) — « Classeur : la facture qui se numérote »
- [ ] Idée : « La facture qui se raconte » — à l'enregistrement d'un classeur de factures, proposer d'un clic de le suivre dans les relances de Documents (client, montant TTC, échéance lus dans le classeur), pour que les factures faites dans le Classeur soient relancées et soldées comme celles écrites dans Documents
- [ ] Idée : « Le ruban de contrôle » — à côté d'une colonne de totaux de ligne, une fine bande dans la marge qui montre d'un coup d'œil, cellule par cellule, quelle ligne chaque formule compte (trait droit = la sienne, flèche = une autre), pour vérifier visuellement un tableau entier sans ouvrir une seule formule
- [x] « Le diaporama se relit » — contrôle avant présentation (`varium-slides/src/relecture.rs`, Diapositive → Relire le diaporama… : diapositives vides, texte coupé ou trop réduit mesuré comme dans le PDF, images introuvables, objets hors champ, champs sans valeur, réponses de quiz vides, fautes d'orthographe, titres absents ou en double, murs de texte, notes oubliées ; « Supprimer » et « Ramener » en un clic, avec annulation) — « Relire le diaporama »
- [x] « Répétition générale » — diaporama d'essai arrêté sur chaque diapositive signalée par la relecture, remarques en surimpression (graves d'abord), arrêt précédent/suivant, « Corriger » qui sort sur la diapositive avec l'objet en cause sélectionné et « Reprendre » qui relit et repart de là, option « Seulement ce qui est à corriger » (`varium-slides/src/repetition.rs`, Diapositive → Répétition générale) — « Présentation : répétition générale »
- [x] « Le trac en moins » — après « Répéter le minutage », la fenêtre du minutage repère les diapositives où l'on s'attarde (au moins le double de la médiane et 30 s) et celles que l'on survole (hors titres et sections), propose « Scinder en deux » (moitié des blocs sur une diapositive « (suite) », deux colonnes séparées) et « Fusionner » deux éclairs consécutifs, en un clic annulable (`varium-slides/src/trac.rs`) — « Présentation : le trac en moins »
- [x] « Le fil rouge » — dans le mode présentateur, barre du temps écoulé face au minutage répété (repère par diapositive, trait de l'endroit prévu), « À l'heure » / « 1 min d'avance » / « 50 s de retard : la diapositive 5 peut être survolée » (les plus longues à venir, ni titres, sections ni quiz, deux au plus), heure de fin estimée, tolérance de 30 s ou 2,5 % (`varium-slides/src/fil_rouge.rs`) — « Présentation : le fil rouge »
- [x] « La montre au poignet du public » — mode présentateur : « ⏭ Conclure » (touche C) saute au début du bloc de conclusion (titres de fin reconnus dans les six langues, sinon dernière diapositive de titre ou de section), mis en avant en orange quand il ne reste que le temps prévu pour conclure ; à la fin, fenêtre « Diapositives sautées » avec leur PDF (« complément ») et un message prêt à envoyer (`varium-slides/src/conclure.rs`) — « Présentation : la montre au poignet du public »
- [ ] Idée : « Les questions qu'on n'a pas eu le temps de poser » — sur la diapositive « Questions ? », afficher en grand un code QR vers un petit formulaire local (serveur de la démo) où le public laisse ses questions ; à la fin, Varium les range sous chaque diapositive concernée et prépare les réponses à envoyer avec le complément PDF
- [x] « Lisible du fond de la salle » — salles types ou mesures (dernier rang, largeur d'écran, lumière allumée), hauteur réelle des lettres et distance de lecture de chaque texte mesurées comme dans le PDF, contraste délavé par la lumière, « Agrandir » et « Plus de contraste » en un clic pour les formes, aperçu de la diapositive vue du dernier rang (`varium-slides/src/salle.rs`, Diapositive → Lisible du fond de la salle ?…) — « Présentation : lisible du fond de la salle »
- [x] « Plan de salle » — taille du texte du thème en quatre crans enregistrée dans le diaporama (`text_scale`, absente des anciens fichiers) et suivie par l'écran, le PDF, l'ODP et le HTML ; « 🏟 Adapter le thème à la salle » choisit le premier cran où tout se lit du dernier rang (jamais à la baisse) et agrandit les formes trop petites ; une fois la salle décrite, formes entourées d'orange et alerte « Trop petit pour le dernier rang » avec « Agrandir » dans l'inspecteur (`varium-slides/src/salle.rs`) — « Présentation : plan de salle »
- [ ] Idée : « Le dernier rang en direct » — pendant la présentation, sur le téléphone d'un collègue assis au fond (code QR du mode présentateur), un bouton « Je ne lis pas » qui marque la diapositive courante ; à la fin, Varium propose « Adapter » sur exactement ces diapositives-là
- [ ] Tableau croisé : déplacer la sortie quand on insère des lignes ; vrai `table:data-pilot-table` en ODS
- [ ] Mise en page : crénage, ligatures, césure ; polices CJK
- [ ] Varium par défaut pour ses fichiers sous Windows et macOS (extensions propres plutôt que `.json`)
- [ ] Présentation : poignées de redimensionnement des objets tournés
- [ ] Idée : « Le document se relit » — lecture à voix haute avec mise en évidence et dictée vocale (reconnaissance du système) pour écrire sans clavier
- [x] Classeur : Valeur cible et Solveur (contraintes, entiers, rapport de sensibilité, garder ou restaurer ; `solveur.rs`, Données → Valeur cible… / Solveur…)
- [x] Classeur : feuille de prévision avec aperçu (`feuille_prevision.rs`, Données → Feuille de prévision…) et fonctions PREVISION.LINEAIRE, TENDANCE, CROISSANCE, DROITEREG, PREVISION.ETS
- [x] Classeur : anomalies expliquées et doublons, « Supprimer les doublons » annulable (`anomalies.rs`, Données → Anomalies et doublons…)
- [x] Présentation : export en GIF animé (réglages, progression, annulation ; Fichier → Exporter → GIF animé…)
- [x] Présentation : diapositives Quiz et Résultats (réponses, minuteur, révélation pendant le diaporama, barres ou nuage de mots ; Insertion → Quiz / Résultats)
- [x] Documents : Comparer avec… (résumé, modifications suivies, PDF de comparaison ; `comparer.rs`)
- [x] Documents : publipostage « un fichier par destinataire » en ZIP (PDF, DOCX, ODT ; nom des fichiers à champs, lignes incomplètes signalées)
- [x] Documents : numérotation des titres, légendes et renvois (Insertion → Légende… / Renvoi…, clic dans la vue page ; `renvois.rs`)

## 12. iPad (iPadOS natif)
- [x] Compilation pour iOS : fonctions d'eframe par plateforme (presse-papiers arboard, Wayland, X11 et rfd seulement sur le bureau), `sys-locale` sur iOS — « Varium sur iPad »
- [x] Couche UIKit par objc2 (`crates/varium/src/ios/`) : sélecteur de documents (ouvrir sur place, dossiers), « Enregistrer dans… », feuille de partage pour les exports, impression, dossier « Varium » dans Fichiers, « Ouvrir dans Varium » (types de documents, `application:openURL:options:`), presse-papiers avec HTML, clavier matériel et raccourcis ⌘ (aide en tenant ⌘), lecture à voix haute (AVSpeechSynthesizer), téléchargements (NSURLSession), marges sûres et clavier virtuel — idem, à valider sur un vrai iPad
- [x] Empaquetage sans projet Xcode (`packaging/ios/build.sh`), CI sur simulateur d'iPad avec captures portrait/paysage, envoi TestFlight depuis la Release quand les secrets sont là (`packaging/ios/README.md`) — idem
- [ ] iPhone (`UIDeviceFamily` 1) après essais de l'interface en largeur étroite
- [ ] Garder l'accès aux documents ouverts hors de Varium après une relance (signets de sécurité `bookmarkData`)
- [ ] Cycle de vie par scènes (UIScene) et plusieurs fenêtres, quand winit le permettra ; exigé par Apple après iOS 26
- [x] Interface tactile (mode tablette) : cibles de 44 pt, tiroirs et feuilles, barres au-dessus du clavier, défilement au doigt avec élan, pincer pour zoomer, appui long, Apple Pencil avec pression et rejet de la paume — version 0.8.0
- [x] Lancement vérifié dans le simulateur iPad Pro 13" (iOS 26) : limites GPU de l'appareil, zone sûre, clavier matériel avec AccessKit — version 0.8.0
- [ ] Rotation en paysage dans le test du simulateur (la capture « paysage » reste en portrait)
- [ ] Survol du pointeur et défilement au trackpad (winit 0.31), double-tape de l'Apple Pencil
- [ ] Page de l'App Store (captures, description, confidentialité) et première soumission
