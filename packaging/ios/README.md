# Varium pour iPad (iPadOS)

Varium tourne sur iPad comme application **native** : le même code Rust (egui, wgpu sur
Metal), une couche UIKit dans `crates/varium/src/ios/` (sélecteur de documents, partage,
impression, presse-papiers, clavier matériel, lecture à voix haute), et ce dossier pour
l'empaquetage :

| Fichier | Rôle |
| --- | --- |
| `Info.plist` | identité de l'app, orientations, types de documents (« Ouvrir dans Varium »), dossier visible dans Fichiers |
| `Varium.entitlements` | droits de signature (complétés avec l'équipe lue dans le profil) |
| `Assets.xcassets/` | icône (carré plein cadre tiré de `crates/varium/assets/icon-1024.png`), compilée par `actool` |
| `build.sh` | construit `Varium.app` (simulateur) ou l'IPA signée (appareil), sans projet Xcode |
| `simulateur.sh` | lance l'app dans un simulateur d'iPad et prend des captures (utilisé par la CI) |

Les builds partent sur **TestFlight** depuis GitHub Actions (`.github/workflows/release.yml`),
dès que les secrets ci-dessous sont enregistrés. Sans eux, la Release contient seulement
`varium-ios-simulateur.zip` et le journal de l'action dit quels secrets manquent.

> **iPad seulement, pour l'instant.** `UIDeviceFamily` vaut `2` (iPad). Un appareil peut
> être ajouté plus tard, jamais retiré d'une app publiée : l'iPhone (`1`) viendra quand
> l'interface aura été essayée sur un vrai téléphone. Il suffira d'ajouter `1` à
> `UIDeviceFamily` dans `Info.plist` et de passer `--target-device iphone` en plus à
> `actool` dans `build.sh`.

## 1. Une fois pour toutes : Apple Developer et App Store Connect

Il faut le compte Apple Developer Program (payant) et le rôle *Account Holder* ou *Admin*.

### 1.1 L'identifiant d'app (App ID)

1. <https://developer.apple.com/account/resources/identifiers/list> → **+**.
2. **App IDs** → *Continue* → type **App** → *Continue*.
3. Description : `Varium` ; *Bundle ID* : **Explicit**, `io.github.maxlestage.varium`.
4. Aucune *Capability* à cocher (ni iCloud, ni notifications) → *Continue* → *Register*.

### 1.2 Le certificat « Apple Distribution » (fichier .p12)

**Avec un Mac** :

1. *Trousseaux d'accès* → menu *Trousseaux d'accès* → *Assistant de certification* →
   *Demander un certificat à une autorité de certificat…* : votre adresse, votre nom,
   *Enregistrée sur disque* → `CertificateSigningRequest.certSigningRequest`.
2. <https://developer.apple.com/account/resources/certificates/list> → **+** →
   **Apple Distribution** → envoyez le fichier de demande → téléchargez
   `distribution.cer` et double-cliquez dessus (il rejoint le trousseau *session*,
   à côté de sa clé privée).
3. Dans *Trousseaux d'accès* → *Mes certificats* : clic droit sur
   « Apple Distribution: … » → *Exporter…* → format **.p12**, avec un mot de passe
   (c'est `IOS_CERTIFICATE_PASSWORD`).

**Sans Mac** (Linux, avec OpenSSL 3) :

```sh
openssl genrsa -out varium-distribution.key 2048
openssl req -new -key varium-distribution.key -out varium.csr \
  -subj "/emailAddress=vous@exemple.fr/CN=Votre Nom/C=FR"
# envoyez varium.csr au portail (étape 2 ci-dessus), téléchargez distribution.cer, puis :
openssl x509 -inform der -in distribution.cer -out distribution.pem
openssl pkcs12 -export -legacy -inkey varium-distribution.key -in distribution.pem \
  -out distribution.p12          # demande le mot de passe du .p12
```

(`-legacy` : le trousseau de macOS ne lit pas le chiffrement par défaut d'OpenSSL 3.)
Gardez la clé `.key` et le `.p12` en lieu sûr : ils permettent de signer au nom de l'équipe.

### 1.3 Le profil de provisionnement « App Store »

1. <https://developer.apple.com/account/resources/profiles/list> → **+**.
2. *Distribution* → **App Store Connect** → *Continue*.
3. App ID : `io.github.maxlestage.varium` → certificat : celui de l'étape 1.2.
4. Nom : `Varium App Store` → *Generate* → téléchargez `Varium_App_Store.mobileprovision`.

Le profil expire avec le certificat (un an) : il faudra alors refaire 1.2 et 1.3 et mettre
à jour les secrets.

### 1.4 La fiche de l'app dans App Store Connect

1. <https://appstoreconnect.apple.com/apps> → **+** → *Nouvelle app*.
2. Plateforme **iOS** ; nom : `Varium` (s'il est déjà pris sur l'App Store, par exemple
   `Varium — documents`) ; langue principale : **Français** ; identifiant de lot :
   `io.github.maxlestage.varium` ; SKU : `varium` ; accès complet.

### 1.5 La clé d'API App Store Connect

1. App Store Connect → **Utilisateurs et accès** → **Intégrations** → **API App Store
   Connect** → *Clés d'équipe* (la première fois, *Demander l'accès*, réservé à
   l'Account Holder).
2. **+** → nom : `GitHub Actions` ; accès : **Gestionnaire d'apps** (*App Manager*).
3. Téléchargez `AuthKey_XXXXXXXXXX.p8` — **une seule fois possible** — et notez
   l'**ID de clé** (`XXXXXXXXXX`) et l'**ID d'émetteur** (*Issuer ID*, un UUID en haut de
   la page).

## 2. Les secrets GitHub

Dépôt GitHub → **Settings** → **Secrets and variables** → **Actions** → *New repository
secret*, un par ligne :

| Secret | Contenu |
| --- | --- |
| `IOS_CERTIFICATE_P12` | le `.p12` en base64 |
| `IOS_CERTIFICATE_PASSWORD` | le mot de passe du `.p12` |
| `IOS_PROVISIONING_PROFILE` | le `.mobileprovision` en base64 |
| `APPSTORE_API_KEY_ID` | l'ID de clé (`XXXXXXXXXX`) |
| `APPSTORE_API_ISSUER_ID` | l'ID d'émetteur (UUID) |
| `APPSTORE_API_PRIVATE_KEY` | le contenu du `.p8`, tel quel (lignes `-----BEGIN PRIVATE KEY-----` comprises) |

Pour le base64 (une seule ligne, sans retour) :

```sh
base64 -i distribution.p12 | pbcopy                       # macOS : copié dans le presse-papiers
base64 -w0 distribution.p12                               # Linux : à copier depuis le terminal
base64 -i Varium_App_Store.mobileprovision | pbcopy
```

Ou, avec l'outil `gh` :

```sh
gh secret set IOS_CERTIFICATE_P12 --body "$(base64 -i distribution.p12)"
gh secret set IOS_CERTIFICATE_PASSWORD
gh secret set IOS_PROVISIONING_PROFILE --body "$(base64 -i Varium_App_Store.mobileprovision)"
gh secret set APPSTORE_API_KEY_ID --body XXXXXXXXXX
gh secret set APPSTORE_API_ISSUER_ID --body 00000000-0000-0000-0000-000000000000
gh secret set APPSTORE_API_PRIVATE_KEY < AuthKey_XXXXXXXXXX.p8
```

## 3. Envoyer une build sur TestFlight

- **Sans nouvelle version** : GitHub → **Actions** → **Release** → *Run workflow* →
  tag : la version courante (ex. `v0.7.0`, ignoré ici), cochez **TestFlight seulement**
  → *Run workflow*. Seul le travail *iPadOS* tourne.
- **Avec une version** : `git tag v0.8.0 && git push origin v0.8.0` (ou *Run workflow*
  sans cocher) : versions de bureau, Release GitHub **et** TestFlight.

Le numéro de version (`CFBundleShortVersionString`) vient de `Cargo.toml` ; le numéro de
build (`CFBundleVersion`) est le numéro de l'exécution GitHub Actions, toujours croissant
comme l'exige App Store Connect. Le travail *iPadOS* : trousseau temporaire, import du
certificat et du profil, `packaging/ios/build.sh appareil`, puis
`xcrun altool --upload-app` avec la clé d'API ; le trousseau est effacé à la fin.

Ensuite, dans App Store Connect → Varium → **TestFlight** :

1. La build apparaît *En traitement* (5 à 30 min). La question du chiffrement ne se pose
   pas (`ITSAppUsesNonExemptEncryption` = non, dans `Info.plist`).
2. **Tests internes** → *+* : un groupe « Interne », ajoutez-vous (et les membres de
   l'équipe) ; les nouvelles builds leur sont proposées d'office.
3. Pour des testeurs hors de l'équipe : **Tests externes** (première build relue par Apple,
   en général sous 24 h), par adresse ou lien public.

## 4. Installer sur l'iPad avec TestFlight

1. Sur l'iPad, installez **TestFlight** depuis l'App Store.
2. Ouvrez l'invitation (courriel ou lien public) → *Accepter* → **Installer**.
3. Les builds suivantes arrivent dans TestFlight (*Mettre à jour*). Une build TestFlight
   expire après 90 jours.

Dans l'app **Fichiers** → *Sur l'iPad* → **Varium** : vos documents, et le dossier
« Données Varium » (modèles, dictionnaires, signatures, historique, sauvegardes de secours).
Un fichier `.docx`, `.xlsx`, `.odp`… partagé depuis Mail, Fichiers ou AirDrop propose
« Ouvrir dans Varium ».

## 5. Développer sur son propre iPad (sans TestFlight)

Il faut un Mac avec Xcode, Rust (`rustup target add aarch64-apple-ios aarch64-apple-ios-sim`)
et l'iPad relié en USB ou sur le même réseau.

**Dans le simulateur** (aucune signature) :

```sh
packaging/ios/build.sh simulateur
open -a Simulator                                  # puis choisissez un iPad
xcrun simctl install booted dist/ios/Varium.app
xcrun simctl launch --console booted io.github.maxlestage.varium
# ou, comme la CI, avec captures : packaging/ios/simulateur.sh dist/ios/Varium.app captures
```

`VARIUM_PROFIL_CARGO=dev packaging/ios/build.sh simulateur` va plus vite (sans
optimisations de Varium).

**Sur l'iPad** :

1. Sur l'iPad : *Réglages* → *Confidentialité et sécurité* → **Mode développeur** (il
   n'apparaît qu'après avoir branché l'iPad au Mac avec Xcode ouvert).
2. Xcode → *Window* → *Devices and Simulators* : l'iPad apparaît ; copiez son identifiant
   et ajoutez-le dans le portail (*Devices* → **+**).
3. Xcode → *Settings* → *Accounts* → votre équipe → *Manage Certificates* → **+** →
   **Apple Development**.
4. Portail → *Profiles* → **+** → **iOS App Development** → App ID Varium → certificat de
   développement → l'iPad → téléchargez `Varium_Dev.mobileprovision`.
5. Puis :

```sh
security find-identity -v -p codesigning           # le nom « Apple Development: … »
IOS_SIGN_IDENTITY="Apple Development: Votre Nom (XXXXXXXXXX)" \
IOS_PROVISIONING_PROFILE_PATH=~/Downloads/Varium_Dev.mobileprovision \
  packaging/ios/build.sh appareil
xcrun devicectl list devices                       # l'identifiant de l'iPad
xcrun devicectl device install app --device <identifiant> dist/ios/Varium.app
xcrun devicectl device process launch --device <identifiant> io.github.maxlestage.varium
```

Les journaux (`log`, `env_logger`) : app **Console** du Mac → l'iPad → filtre `varium`.
Pour déboguer : Xcode → *Debug* → *Attach to Process* → `varium` (profil de développement
seulement, qui permet `get-task-allow`).

## 6. Ce qui diffère du bureau

- **Fichiers** : « Ouvrir » présente le sélecteur de documents d'iPadOS (iCloud Drive,
  Sur l'iPad, fournisseurs installés) ; le document reste à sa place et *Enregistrer* le
  réécrit au même endroit pendant la session. *Enregistrer sous* écrit dans le dossier de
  Varium puis propose de le déplacer ailleurs (*Annuler* le laisse dans Varium). Les
  exports (PDF, DOCX, ODT, XLSX, PPTX…) ouvrent la feuille de partage (Enregistrer dans
  Fichiers, Mail, AirDrop, Imprimer…). Imprimer ouvre la feuille d'impression d'iPadOS.
- **Clavier matériel** (Magic Keyboard…) : flèches, Échap, Tab, Entrée, raccourcis ⌘ comme
  sur le Mac ; tenir ⌘ montre les principaux raccourcis. ⌘C / ⌘X / ⌘V passent par le
  presse-papiers de l'iPad (HTML compris, pour le collage intelligent de Documents).
- **Lire à voix haute** : voix d'iPadOS de la langue du document (*Réglages* →
  *Accessibilité* → *Contenu énoncé* → *Voix* pour en télécharger de meilleures).
- **Dictionnaires et cours de la BCE** : téléchargés directement par l'app (pas de `curl`).
- **Multitâche** : toutes les orientations, Split View, Slide Over et Stage Manager.

Limites connues (à vérifier sur un vrai iPad) : défilement à deux doigts du trackpad, pas
de survol du pointeur (winit 0.30), accès à un document hors de Varium perdu après une
relance de l'app (il faut le rouvrir depuis Fichiers), une seule fenêtre (pas de
multi-scènes). Lire le presse-papiers ailleurs que par ⌘V ou le menu Édition peut faire
demander « Autoriser le collage ? » par iPadOS (*Réglages* → *Varium* → *Coller depuis
d'autres apps* → *Autoriser*).
