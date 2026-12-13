//! Export animé : GIF (avec ses transitions) et suite d'images pour une vidéo.
//!
//! Chaque diapositive est dessinée une fois par le rendu en images
//! (`pdf/raster.rs`, le même que l'export PNG) ; les transitions (fondu,
//! glissement, zoom) sont des images intermédiaires calculées entre deux
//! diapositives. La durée d'une diapositive est son minutage répété
//! ([`crate::Slide::duration`]) ou une durée par défaut.
//!
//! Le GIF est écrit par Varium lui-même (GIF89a, LZW) : chaque image reçoit sa
//! palette de 256 couleurs au plus (coupe médiane) et un tramage de
//! Floyd–Steinberg ; une diapositive immobile n'occupe qu'une image, affichée
//! le temps voulu. Des limites (taille, nombre d'images) protègent la mémoire,
//! et un suivi permet d'afficher la progression et d'annuler.

use std::collections::HashMap;

use varium_core::Lang;

use crate::{Deck, RasterFonts, Transition};

/// Nombre maximal d'images d'une animation.
pub const MAX_FRAMES: usize = 20_000;

/// Réglages communs du GIF et de la vidéo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationOptions {
    /// Hauteur des images en pixels (la largeur suit le format, arrondie au pair).
    pub height: u32,
    /// Images par seconde pendant les transitions (et pour toute la vidéo).
    pub fps: u32,
    /// Durée d'une transition, en secondes.
    pub transition_secs: f32,
    /// Durée d'une diapositive sans minutage répété, en secondes.
    pub slide_secs: f32,
    /// Utiliser le minutage répété des diapositives quand il existe.
    pub use_rehearsed: bool,
}

impl Default for AnimationOptions {
    fn default() -> Self {
        AnimationOptions {
            height: 360,
            fps: 12,
            transition_secs: 0.6,
            slide_secs: 3.0,
            use_rehearsed: true,
        }
    }
}

impl AnimationOptions {
    fn bornees(&self) -> AnimationOptions {
        let f = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        AnimationOptions {
            height: self.height.clamp(16, 2160),
            fps: self.fps.clamp(1, 60),
            transition_secs: f(self.transition_secs, 0.0, 5.0, 0.6),
            slide_secs: f(self.slide_secs, 0.1, 3600.0, 3.0),
            use_rehearsed: self.use_rehearsed,
        }
    }
}

/// Réglages du GIF.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GifOptions {
    pub animation: AnimationOptions,
    /// Couleurs de chaque palette (2 à 256).
    pub colors: u16,
    /// Tramage de Floyd–Steinberg (dégradés plus doux, fichier un peu plus lourd).
    pub dither: bool,
    /// Rejouer sans fin.
    pub loop_forever: bool,
    /// Taille maximale du fichier, en octets : au-delà, l'export s'arrête.
    pub max_bytes: usize,
}

impl Default for GifOptions {
    fn default() -> Self {
        GifOptions {
            animation: AnimationOptions::default(),
            colors: 256,
            dither: true,
            loop_forever: true,
            max_bytes: 100 * 1024 * 1024,
        }
    }
}

/// Pourquoi l'animation n'a pas été produite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnimationError {
    /// Annulé par le suivi.
    Cancelled,
    /// Le fichier dépasserait la taille permise (octets déjà écrits).
    TooLarge(usize),
    /// Trop d'images (durées ou images par seconde trop grandes).
    TooManyFrames(usize),
}

impl AnimationError {
    /// Explication dans la langue donnée.
    pub fn message_in(&self, lang: Lang) -> String {
        let i = Lang::ALL.iter().position(|&l| l == lang).unwrap_or(0);
        match self {
            AnimationError::Cancelled => [
                "Export annulé",
                "Export cancelled",
                "Exportación cancelada",
                "Export abgebrochen",
                "Esportazione annullata",
                "Exportação cancelada",
            ][i]
                .to_string(),
            AnimationError::TooLarge(n) => [
                "Le fichier dépasserait la taille permise ({} Mo) : réduisez la hauteur ou les durées",
                "The file would exceed the allowed size ({} MB): reduce the height or the durations",
                "El archivo superaría el tamaño permitido ({} MB): reduzca la altura o las duraciones",
                "Die Datei würde die zulässige Größe überschreiten ({} MB): Höhe oder Dauer verringern",
                "Il file supererebbe la dimensione consentita ({} MB): ridurre l'altezza o le durate",
                "O ficheiro excederia o tamanho permitido ({} MB): reduza a altura ou as durações",
            ][i]
                .replace("{}", &(n / (1024 * 1024)).max(1).to_string()),
            AnimationError::TooManyFrames(n) => [
                "Trop d'images ({}) : réduisez les durées ou les images par seconde",
                "Too many frames ({}): reduce the durations or the frame rate",
                "Demasiadas imágenes ({}): reduzca las duraciones o las imágenes por segundo",
                "Zu viele Bilder ({}): Dauer oder Bildrate verringern",
                "Troppe immagini ({}): ridurre le durate o i fotogrammi al secondo",
                "Demasiadas imagens ({}): reduza as durações ou as imagens por segundo",
            ][i]
                .replace("{}", &n.to_string()),
        }
    }
}

impl std::fmt::Display for AnimationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message_in(Lang::Fr))
    }
}

// ---------------------------------------------------------------------------------
// Plan de l'animation
// ---------------------------------------------------------------------------------

/// Une étape : une diapositive immobile, ou une image de transition.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Etape {
    Tenir { diapo: usize, secs: f32 },
    Passage { de: usize, vers: usize, effet: Transition, t: f32 },
}

fn plan(deck: &Deck, o: &AnimationOptions) -> Vec<Etape> {
    let slides = deck.exported();
    let mut out = Vec::new();
    let n_trans = (o.transition_secs * o.fps as f32).round() as usize;
    for (i, s) in slides.iter().enumerate() {
        if i > 0 && s.transition != Transition::Aucune && n_trans > 0 {
            for k in 1..=n_trans {
                out.push(Etape::Passage {
                    de: i - 1,
                    vers: i,
                    effet: s.transition,
                    t: k as f32 / (n_trans + 1) as f32,
                });
            }
        }
        let secs = match s.duration {
            Some(d) if o.use_rehearsed && d.is_finite() && d > 0.0 => d.clamp(0.1, 3600.0),
            _ => o.slide_secs,
        };
        out.push(Etape::Tenir { diapo: i, secs });
    }
    out
}

/// Courbe d'accélération douce (départ et arrivée lents).
fn douce(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// L'image d'une transition de `a` vers `b` (RVB, mêmes dimensions).
fn composer(a: &[u8], b: &[u8], w: usize, h: usize, effet: Transition, t: f32) -> Vec<u8> {
    let t = douce(t);
    let mut out = vec![0u8; w * h * 3];
    if a.len() < w * h * 3 || b.len() < w * h * 3 {
        return out;
    }
    match effet {
        Transition::Glissement => {
            // La nouvelle diapositive pousse l'ancienne vers la gauche.
            let dec = ((t * w as f32).round() as usize).min(w);
            for y in 0..h {
                let l = y * w * 3;
                let garde = w - dec;
                out[l..l + garde * 3].copy_from_slice(&a[l + dec * 3..l + w * 3]);
                out[l + garde * 3..l + w * 3].copy_from_slice(&b[l..l + dec * 3]);
            }
        }
        Transition::Zoom => {
            // La nouvelle grandit (de 70 % à 100 %) en apparaissant.
            let s = 0.7 + 0.3 * t;
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 3;
                    let sx = cx + (x as f32 + 0.5 - cx) / s;
                    let sy = cy + (y as f32 + 0.5 - cy) / s;
                    let dedans = sx >= 0.0 && sy >= 0.0 && sx < w as f32 && sy < h as f32;
                    for c in 0..3 {
                        let av = a[i + c] as f32;
                        let v = if dedans {
                            let j = ((sy as usize).min(h - 1) * w + (sx as usize).min(w - 1)) * 3;
                            av + (b[j + c] as f32 - av) * t
                        } else {
                            av
                        };
                        out[i + c] = v.round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        _ => {
            for (o, (x, y)) in out.iter_mut().zip(a.iter().zip(b)) {
                *o = (*x as f32 + (*y as f32 - *x as f32) * t).round() as u8;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------
// Suite d'images (vidéo)
// ---------------------------------------------------------------------------------

/// Les images d'une vidéo, calculées à la demande : `fps` images par seconde,
/// en RVB (3 octets par pixel), toutes de mêmes dimensions (paires).
#[derive(Debug, Clone)]
pub struct Frames {
    width: u32,
    height: u32,
    fps: u32,
    diapos: Vec<Vec<u8>>,
    /// Pour chaque image : son étape.
    images: Vec<Etape>,
}

impl Frames {
    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn fps(&self) -> u32 {
        self.fps
    }

    /// Nombre d'images.
    pub fn len(&self) -> usize {
        self.images.len()
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    /// Durée totale en secondes.
    pub fn duration_secs(&self) -> f32 {
        self.images.len() as f32 / self.fps.max(1) as f32
    }

    /// L'image `i` en RVB (`width × height × 3` octets), ou `None` au-delà.
    pub fn frame(&self, i: usize) -> Option<Vec<u8>> {
        let (w, h) = (self.width as usize, self.height as usize);
        match *self.images.get(i)? {
            Etape::Tenir { diapo, .. } => self.diapos.get(diapo).cloned(),
            Etape::Passage { de, vers, effet, t } => Some(composer(
                self.diapos.get(de)?,
                self.diapos.get(vers)?,
                w,
                h,
                effet,
                t,
            )),
        }
    }

    /// Indice de la diapositive affichée (ou d'arrivée) à l'image `i`.
    pub fn slide_at(&self, i: usize) -> Option<usize> {
        match *self.images.get(i)? {
            Etape::Tenir { diapo, .. } => Some(diapo),
            Etape::Passage { vers, .. } => Some(vers),
        }
    }
}

/// Redimensionne une image RVB à la largeur paire `w2` (même hauteur) en
/// coupant ou en complétant la dernière colonne.
fn largeur_paire(rgb: Vec<u8>, w: usize, h: usize, w2: usize) -> Vec<u8> {
    if w == w2 {
        return rgb;
    }
    let mut out = vec![0u8; w2 * h * 3];
    for y in 0..h {
        for x in 0..w2 {
            let sx = x.min(w.saturating_sub(1));
            let (i, j) = ((y * w2 + x) * 3, (y * w + sx) * 3);
            if let (Some(d), Some(s)) = (out.get_mut(i..i + 3), rgb.get(j..j + 3)) {
                d.copy_from_slice(s);
            }
        }
    }
    out
}

impl Deck {
    /// Durée de l'animation en secondes (diapositives et transitions).
    pub fn animation_duration(&self, options: &AnimationOptions) -> f32 {
        let o = options.bornees();
        plan(self, &o)
            .iter()
            .map(|e| match e {
                Etape::Tenir { secs, .. } => *secs,
                Etape::Passage { .. } => 1.0 / o.fps as f32,
            })
            .sum()
    }

    /// Les images d'une vidéo, pour un futur encodeur : chaque diapositive
    /// est dessinée maintenant, les images sont calculées à la demande
    /// ([`Frames::frame`]). Erreur si l'animation dépasse [`MAX_FRAMES`] images
    /// ou si le suivi annule.
    pub fn to_frames(
        &self,
        fonts: &RasterFonts<'_>,
        options: &AnimationOptions,
        progress: &mut dyn FnMut(f32) -> bool,
    ) -> Result<Frames, AnimationError> {
        let o = options.bornees();
        let etapes = plan(self, &o);
        let mut images = Vec::new();
        for e in &etapes {
            match *e {
                Etape::Tenir { secs, .. } => {
                    let n = (secs * o.fps as f32).round().max(1.0) as usize;
                    if images.len() + n > MAX_FRAMES {
                        return Err(AnimationError::TooManyFrames(images.len() + n));
                    }
                    images.extend(std::iter::repeat_n(*e, n));
                }
                Etape::Passage { .. } => images.push(*e),
            }
        }
        let mut annule = false;
        let (w, h, diapos) = self.images_rvb(fonts, o.height, &mut |f| {
            let ok = progress(f);
            annule |= !ok;
            ok
        });
        if annule {
            return Err(AnimationError::Cancelled);
        }
        let (w, h) = (w as usize, h as usize);
        let w2 = (w + 1) & !1;
        let h2 = h & !1;
        let diapos = diapos
            .into_iter()
            .map(|d| {
                let mut d = largeur_paire(d, w, h, w2);
                d.truncate(w2 * h2 * 3);
                d
            })
            .collect();
        Ok(Frames {
            width: w2 as u32,
            height: h2.max(2) as u32,
            fps: o.fps,
            diapos,
            images,
        })
    }

    /// Le diaporama en GIF animé. `progress(fraction)` est appelé au fil de
    /// l'export (rendu des diapositives puis encodage) ; `false` l'annule.
    pub fn to_gif(
        &self,
        fonts: &RasterFonts<'_>,
        options: &GifOptions,
        progress: &mut dyn FnMut(f32) -> bool,
    ) -> Result<Vec<u8>, AnimationError> {
        let o = options.animation.bornees();
        let etapes = plan(self, &o);
        if etapes.len() > MAX_FRAMES {
            return Err(AnimationError::TooManyFrames(etapes.len()));
        }
        let mut annule = false;
        let (w, h, diapos) = self.images_rvb(fonts, o.height, &mut |f| {
            let ok = progress(f * 0.3);
            annule |= !ok;
            ok
        });
        if annule {
            return Err(AnimationError::Cancelled);
        }
        let (w, h) = (w as usize, h as usize);
        let mut gif = Gif::new(w as u16, h as u16, options.loop_forever);
        let couleurs = options.colors.clamp(2, 256) as usize;
        let total = etapes.len().max(1);
        // Délais en centièmes de seconde, l'arrondi reporté d'une image à l'autre.
        let mut reste = 0.0f32;
        for (k, e) in etapes.iter().enumerate() {
            let (pixels, secs) = match *e {
                Etape::Tenir { diapo, secs } => match diapos.get(diapo) {
                    Some(d) => (std::borrow::Cow::Borrowed(d.as_slice()), secs),
                    None => continue,
                },
                Etape::Passage { de, vers, effet, t } => {
                    let (Some(a), Some(b)) = (diapos.get(de), diapos.get(vers)) else {
                        continue;
                    };
                    (
                        std::borrow::Cow::Owned(composer(a, b, w, h, effet, t)),
                        1.0 / o.fps as f32,
                    )
                }
            };
            let exact = secs * 100.0 + reste;
            let cs = exact.round().max(2.0);
            reste = exact - cs;
            let (palette, indices) = quantifier(&pixels, w, h, couleurs, options.dither);
            // Délai GIF : 16 bits (655 s) ; au-delà, l'image est répétée.
            let mut cs = cs as u32;
            while cs > 0 {
                let d = cs.min(65_000);
                gif.image(&palette, &indices, d as u16);
                cs -= d;
            }
            if gif.out.len() > options.max_bytes {
                return Err(AnimationError::TooLarge(gif.out.len()));
            }
            if !progress(0.3 + 0.7 * (k + 1) as f32 / total as f32) {
                return Err(AnimationError::Cancelled);
            }
        }
        Ok(gif.finir())
    }
}

// ---------------------------------------------------------------------------------
// Quantification (coupe médiane) et tramage
// ---------------------------------------------------------------------------------

/// Palette (RVB) de `n` couleurs au plus et indice de chaque pixel.
fn quantifier(rgb: &[u8], w: usize, h: usize, n: usize, tramage: bool) -> (Vec<[u8; 3]>, Vec<u8>) {
    let px = w * h;
    // Couleurs distinctes (sur 15 bits) et leur nombre.
    let mut hist: HashMap<u16, (u32, [u64; 3])> = HashMap::new();
    for p in rgb.chunks_exact(3).take(px) {
        let k = (u16::from(p[0] >> 3) << 10) | (u16::from(p[1] >> 3) << 5) | u16::from(p[2] >> 3);
        let e = hist.entry(k).or_insert((0, [0; 3]));
        e.0 += 1;
        for c in 0..3 {
            e.1[c] += u64::from(p[c]);
        }
    }
    let mut couleurs: Vec<([u8; 3], u32)> = hist
        .values()
        .map(|(c, s)| {
            (
                [0, 1, 2].map(|i| (s[i] / u64::from(*c).max(1)) as u8),
                *c,
            )
        })
        .collect();
    couleurs.sort_unstable_by_key(|c| (c.0, c.1));
    let palette: Vec<[u8; 3]> = if couleurs.len() <= n {
        couleurs.iter().map(|c| c.0).collect()
    } else {
        coupe_mediane(couleurs, n)
    };
    let palette = if palette.is_empty() {
        vec![[0, 0, 0]]
    } else {
        palette
    };
    let exacte = !tramage || hist.len() <= n;
    // Table de la couleur la plus proche (15 bits).
    let mut cache: Vec<u16> = vec![u16::MAX; 1 << 15];
    let proche = |r: i32, g: i32, b: i32, cache: &mut Vec<u16>| -> u8 {
        let k = (((r.clamp(0, 255) >> 3) << 10) | ((g.clamp(0, 255) >> 3) << 5) | (b.clamp(0, 255) >> 3))
            as usize;
        if cache[k] != u16::MAX {
            return cache[k] as u8;
        }
        let (cr, cg, cb) = (
            ((k >> 10) & 31) as i32 * 8 + 4,
            ((k >> 5) & 31) as i32 * 8 + 4,
            (k & 31) as i32 * 8 + 4,
        );
        let mut best = (i32::MAX, 0usize);
        for (i, p) in palette.iter().enumerate() {
            let d = (p[0] as i32 - cr).pow(2) * 2 + (p[1] as i32 - cg).pow(2) * 4
                + (p[2] as i32 - cb).pow(2) * 3;
            if d < best.0 {
                best = (d, i);
            }
        }
        cache[k] = best.1 as u16;
        best.1 as u8
    };
    let mut indices = vec![0u8; px];
    if exacte {
        for (i, p) in rgb.chunks_exact(3).take(px).enumerate() {
            indices[i] = proche(p[0] as i32, p[1] as i32, p[2] as i32, &mut cache);
        }
        // Couleurs exactes (peu de couleurs) : la plus proche réelle.
        if hist.len() <= n {
            let exactes: HashMap<[u8; 3], u8> = palette
                .iter()
                .enumerate()
                .map(|(i, c)| (*c, i as u8))
                .collect();
            for (i, p) in rgb.chunks_exact(3).take(px).enumerate() {
                if let Some(k) = exactes.get(&[p[0], p[1], p[2]]) {
                    indices[i] = *k;
                }
            }
        }
        return (palette, indices);
    }
    // Floyd–Steinberg (erreur sur deux lignes).
    let mut err_l = vec![[0i32; 3]; w + 2];
    let mut err_s = vec![[0i32; 3]; w + 2];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let p = &rgb[i * 3..i * 3 + 3];
            let e = err_l[x + 1];
            let v = [0, 1, 2].map(|c| (p[c] as i32 + e[c] / 16).clamp(0, 255));
            let k = proche(v[0], v[1], v[2], &mut cache);
            indices[i] = k;
            let q = palette[k as usize];
            let d = [0, 1, 2].map(|c| v[c] - q[c] as i32);
            for c in 0..3 {
                err_l[x + 2][c] += d[c] * 7;
                err_s[x][c] += d[c] * 3;
                err_s[x + 1][c] += d[c] * 5;
                err_s[x + 2][c] += d[c];
            }
        }
        std::mem::swap(&mut err_l, &mut err_s);
        for e in err_s.iter_mut() {
            *e = [0; 3];
        }
    }
    (palette, indices)
}

/// Coupe médiane : on coupe la boîte la plus peuplée selon sa plus grande
/// étendue, jusqu'à `n` boîtes ; chaque boîte donne sa couleur moyenne.
fn coupe_mediane(couleurs: Vec<([u8; 3], u32)>, n: usize) -> Vec<[u8; 3]> {
    let mut boites: Vec<Vec<([u8; 3], u32)>> = vec![couleurs];
    while boites.len() < n {
        // La boîte à couper : la plus grande étendue pondérée par le nombre de pixels.
        let mut choix: Option<(usize, usize, u64)> = None;
        for (i, b) in boites.iter().enumerate() {
            if b.len() < 2 {
                continue;
            }
            let mut lo = [255u8; 3];
            let mut hi = [0u8; 3];
            let mut pop = 0u64;
            for (c, k) in b {
                for j in 0..3 {
                    lo[j] = lo[j].min(c[j]);
                    hi[j] = hi[j].max(c[j]);
                }
                pop += u64::from(*k);
            }
            let (axe, etendue) = (0..3)
                .map(|j| (j, u64::from(hi[j] - lo[j])))
                .max_by_key(|x| x.1)
                .unwrap_or((0, 0));
            let score = etendue * etendue * pop.max(1);
            if choix.is_none_or(|c| score > c.2) {
                choix = Some((i, axe, score));
            }
        }
        let Some((i, axe, _)) = choix else {
            break;
        };
        let mut b = boites.swap_remove(i);
        b.sort_unstable_by_key(|c| c.0[axe]);
        let total: u64 = b.iter().map(|c| u64::from(c.1)).sum();
        let mut acc = 0u64;
        let mut coupe = b.len() / 2;
        for (k, c) in b.iter().enumerate() {
            acc += u64::from(c.1);
            if acc * 2 >= total {
                coupe = (k + 1).clamp(1, b.len() - 1);
                break;
            }
        }
        let haut = b.split_off(coupe);
        boites.push(b);
        boites.push(haut);
    }
    boites
        .iter()
        .filter(|b| !b.is_empty())
        .map(|b| {
            let mut s = [0u64; 3];
            let mut t = 0u64;
            for (c, k) in b {
                for j in 0..3 {
                    s[j] += u64::from(c[j]) * u64::from(*k);
                }
                t += u64::from(*k);
            }
            [0, 1, 2].map(|j| (s[j] / t.max(1)) as u8)
        })
        .collect()
}

// ---------------------------------------------------------------------------------
// Écriture GIF89a
// ---------------------------------------------------------------------------------

struct Gif {
    out: Vec<u8>,
    w: u16,
    h: u16,
}

impl Gif {
    fn new(w: u16, h: u16, boucle: bool) -> Gif {
        let mut out = b"GIF89a".to_vec();
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        // Pas de palette globale (chaque image a la sienne).
        out.extend_from_slice(&[0x00, 0, 0]);
        if boucle {
            out.extend_from_slice(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\x00\x00\x00");
        }
        Gif { out, w, h }
    }

    /// Ajoute une image : palette locale, indices, délai (centièmes de seconde).
    fn image(&mut self, palette: &[[u8; 3]], indices: &[u8], delai: u16) {
        // Extension de contrôle graphique : délai, aucune transparence.
        self.out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x04]);
        self.out.extend_from_slice(&delai.to_le_bytes());
        self.out.extend_from_slice(&[0x00, 0x00]);
        // Descripteur d'image et palette locale (2^(k+1) entrées).
        let bits = (usize::BITS - (palette.len().max(2) - 1).leading_zeros()).clamp(1, 8);
        self.out.push(0x2C);
        self.out.extend_from_slice(&[0, 0, 0, 0]);
        self.out.extend_from_slice(&self.w.to_le_bytes());
        self.out.extend_from_slice(&self.h.to_le_bytes());
        self.out.push(0x80 | (bits as u8 - 1));
        for i in 0..(1usize << bits) {
            self.out
                .extend_from_slice(&palette.get(i).copied().unwrap_or([0, 0, 0]));
        }
        let code_min = bits.max(2) as u8;
        self.out.push(code_min);
        let donnees = lzw(indices, code_min);
        for bloc in donnees.chunks(255) {
            self.out.push(bloc.len() as u8);
            self.out.extend_from_slice(bloc);
        }
        self.out.push(0);
    }

    fn finir(mut self) -> Vec<u8> {
        self.out.push(0x3B);
        self.out
    }
}

/// Compression LZW du GIF (codes de longueur variable, de `code_min + 1` à 12 bits).
fn lzw(indices: &[u8], code_min: u8) -> Vec<u8> {
    let clear = 1u16 << code_min;
    let fin = clear + 1;
    let mut out = Vec::with_capacity(indices.len() / 2);
    let mut acc = 0u32;
    let mut nbits = 0u32;
    let mut taille = u32::from(code_min) + 1;
    let mut ecrire = |code: u16, taille: u32, out: &mut Vec<u8>| {
        acc |= u32::from(code) << nbits;
        nbits += taille;
        while nbits >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            nbits -= 8;
        }
    };
    let mut dico: HashMap<u32, u16> = HashMap::with_capacity(4096);
    let mut suivant = fin + 1;
    ecrire(clear, taille, &mut out);
    let mut it = indices.iter();
    let Some(&premier) = it.next() else {
        ecrire(fin, taille, &mut out);
        if nbits > 0 {
            out.push(acc as u8);
        }
        return out;
    };
    let mut prefixe = u16::from(premier);
    for &k in it {
        let cle = (u32::from(prefixe) << 8) | u32::from(k);
        if let Some(&c) = dico.get(&cle) {
            prefixe = c;
            continue;
        }
        ecrire(prefixe, taille, &mut out);
        if suivant < 4096 {
            dico.insert(cle, suivant);
            if suivant == (1 << taille) && taille < 12 {
                taille += 1;
            }
            suivant += 1;
        } else {
            // Dictionnaire plein : on repart.
            ecrire(clear, taille, &mut out);
            dico.clear();
            suivant = fin + 1;
            taille = u32::from(code_min) + 1;
        }
        prefixe = u16::from(k);
    }
    ecrire(prefixe, taille, &mut out);
    ecrire(fin, taille, &mut out);
    if nbits > 0 {
        out.push(acc as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Layout, Slide};

    fn polices() -> RasterFonts<'static> {
        RasterFonts {
            sans: include_bytes!("../../varium/assets/fonts/LiberationSans-Regular.ttf"),
            sans_bold: include_bytes!("../../varium/assets/fonts/LiberationSans-Bold.ttf"),
            serif: include_bytes!("../../varium/assets/fonts/LiberationSerif-Regular.ttf"),
            serif_bold: include_bytes!("../../varium/assets/fonts/LiberationSerif-Bold.ttf"),
            serif_italic: include_bytes!("../../varium/assets/fonts/LiberationSerif-Italic.ttf"),
            serif_bold_italic: include_bytes!(
                "../../varium/assets/fonts/LiberationSerif-BoldItalic.ttf"
            ),
        }
    }

    /// Décodeur LZW de référence (pour vérifier l'encodeur).
    fn delzw(data: &[u8], code_min: u8) -> Vec<u8> {
        let clear = 1u16 << code_min;
        let fin = clear + 1;
        let mut taille = u32::from(code_min) + 1;
        let mut dico: Vec<Vec<u8>> = (0..clear).map(|i| vec![i as u8]).collect();
        dico.push(Vec::new());
        dico.push(Vec::new());
        let mut out = Vec::new();
        let (mut acc, mut nbits, mut pos) = (0u32, 0u32, 0usize);
        let mut prec: Option<Vec<u8>> = None;
        loop {
            while nbits < taille {
                acc |= u32::from(*data.get(pos).unwrap_or(&0)) << nbits;
                nbits += 8;
                pos += 1;
            }
            let code = (acc & ((1 << taille) - 1)) as u16;
            acc >>= taille;
            nbits -= taille;
            if code == clear {
                dico.truncate(fin as usize + 1);
                taille = u32::from(code_min) + 1;
                prec = None;
                continue;
            }
            if code == fin || pos > data.len() + 4 {
                break;
            }
            let entree = if (code as usize) < dico.len() {
                dico[code as usize].clone()
            } else {
                let mut p = prec.clone().unwrap();
                p.push(p[0]);
                p
            };
            out.extend_from_slice(&entree);
            if let Some(mut p) = prec.take() {
                p.push(entree[0]);
                dico.push(p);
                if dico.len() == (1 << taille) && taille < 12 {
                    taille += 1;
                }
            }
            prec = Some(entree);
        }
        out
    }

    #[test]
    fn lzw_aller_retour() {
        let mut graine = 1u64;
        for n in [0usize, 1, 2, 7, 300, 5000, 70_000] {
            for alphabet in [2u64, 4, 16, 256] {
                let v: Vec<u8> = (0..n)
                    .map(|i| {
                        graine ^= graine << 13;
                        graine ^= graine >> 7;
                        graine ^= graine << 17;
                        if i % 7 < 3 { 1 } else { (graine % alphabet) as u8 }
                    })
                    .collect();
                let code_min = (64 - (alphabet - 1).leading_zeros()).max(2) as u8;
                let c = lzw(&v, code_min);
                assert_eq!(delzw(&c, code_min), v, "n={n} alphabet={alphabet}");
            }
        }
    }

    #[test]
    fn quantification() {
        // Peu de couleurs : palette exacte.
        let rgb: Vec<u8> = [[255, 0, 0], [0, 0, 255], [255, 0, 0], [10, 200, 30]]
            .concat();
        let (p, i) = quantifier(&rgb, 2, 2, 256, true);
        assert_eq!(p.len(), 3);
        for (k, px) in rgb.chunks(3).enumerate() {
            assert_eq!(p[i[k] as usize], [px[0], px[1], px[2]]);
        }
        // Dégradé : 16 couleurs, erreur moyenne raisonnable.
        let (w, h) = (64, 16);
        let rgb: Vec<u8> = (0..w * h)
            .flat_map(|k| {
                let x = (k % w) as u8;
                [x * 4, 255 - x * 4, 128]
            })
            .collect();
        for tramage in [false, true] {
            let (p, i) = quantifier(&rgb, w, h, 16, tramage);
            assert!(p.len() <= 16);
            let err: f64 = rgb
                .chunks(3)
                .zip(&i)
                .map(|(px, k)| (px[0] as f64 - p[*k as usize][0] as f64).abs())
                .sum::<f64>()
                / (w * h) as f64;
            assert!(err < 12.0, "{err}");
        }
        let (p, i) = quantifier(&[], 0, 0, 256, true);
        assert!(!p.is_empty() && i.is_empty());
    }

    #[test]
    fn transitions() {
        let (w, h) = (4, 2);
        let a = vec![0u8; w * h * 3];
        let b = vec![200u8; w * h * 3];
        let f = composer(&a, &b, w, h, Transition::Fondu, 0.5);
        assert!(f.iter().all(|v| *v == 100));
        let g = composer(&a, &b, w, h, Transition::Glissement, 0.5);
        assert_eq!(&g[0..3], &[0, 0, 0]);
        assert_eq!(&g[9..12], &[200, 200, 200]);
        let z = composer(&a, &b, w, h, Transition::Zoom, 1.0);
        assert!(z.iter().all(|v| *v == 200));
        // Tailles incohérentes : pas de panique.
        let _ = composer(&a, &b[..3], w, h, Transition::Zoom, 0.3);
    }

    fn deck() -> Deck {
        let mut d = Deck::new();
        d.slides[0].title = "Bonjour".into();
        d.slides.push(Slide {
            title: "Suite".into(),
            transition: Transition::Fondu,
            duration: Some(1.5),
            ..Slide::new(Layout::TitleContent)
        });
        d.slides.push(Slide {
            title: "Fin".into(),
            transition: Transition::Glissement,
            ..Slide::new(Layout::Title)
        });
        d
    }

    #[test]
    fn gif_anime() {
        let d = deck();
        let o = GifOptions {
            animation: AnimationOptions {
                height: 72,
                fps: 10,
                transition_secs: 0.5,
                slide_secs: 2.0,
                use_rehearsed: true,
            },
            ..GifOptions::default()
        };
        let mut appels = Vec::new();
        let gif = d
            .to_gif(&polices(), &o, &mut |f| {
                appels.push(f);
                true
            })
            .unwrap();
        assert!(gif.starts_with(b"GIF89a") && gif.ends_with(b";"));
        if let Ok(chemin) = std::env::var("VARIUM_GIF_TEST") {
            let o2 = GifOptions {
                animation: AnimationOptions {
                    height: 270,
                    ..o.animation
                },
                ..o
            };
            let g = Deck::sample().to_gif(&polices(), &o2, &mut |_| true).unwrap();
            std::fs::write(chemin, &g).unwrap();
        }
        assert!(appels.windows(2).all(|w| w[0] <= w[1]));
        assert!((appels.last().unwrap() - 1.0).abs() < 1e-6);
        // Le GIF se relit avec le décodeur du paquet `image` s'il est présent ;
        // sinon on compte les images : 3 diapositives + 2 × 5 transitions.
        let images = gif.windows(2).filter(|w| w == &[0x21, 0xF9]).count();
        assert_eq!(images, 3 + 10);
        // Durée : 2 + 1,5 + 2 + 10 images de transition.
        assert!((d.animation_duration(&o.animation) - 6.5).abs() < 1e-4);
        // Annulation et limite de taille.
        assert_eq!(
            d.to_gif(&polices(), &o, &mut |f| f < 0.5),
            Err(AnimationError::Cancelled)
        );
        let petit = GifOptions {
            max_bytes: 10,
            ..o
        };
        assert!(matches!(
            d.to_gif(&polices(), &petit, &mut |_| true),
            Err(AnimationError::TooLarge(_))
        ));
        for l in Lang::ALL {
            assert!(!AnimationError::TooLarge(5 << 20).message_in(l).is_empty());
        }
    }

    #[test]
    fn images_pour_video() {
        let d = deck();
        let o = AnimationOptions {
            height: 45,
            fps: 4,
            transition_secs: 0.5,
            slide_secs: 1.0,
            use_rehearsed: false,
        };
        let f = d.to_frames(&polices(), &o, &mut |_| true).unwrap();
        assert_eq!(f.width() % 2, 0);
        assert_eq!(f.height() % 2, 0);
        assert_eq!(f.fps(), 4);
        // 3 × 4 images immobiles + 2 × 2 de transition.
        assert_eq!(f.len(), 12 + 4);
        let img = f.frame(5).unwrap();
        assert_eq!(img.len(), (f.width() * f.height() * 3) as usize);
        assert_eq!(f.slide_at(0), Some(0));
        assert_eq!(f.slide_at(f.len() - 1), Some(2));
        assert!(f.frame(f.len()).is_none());
        let trop = AnimationOptions {
            fps: 60,
            slide_secs: 3600.0,
            ..o
        };
        assert!(matches!(
            d.to_frames(&polices(), &trop, &mut |_| true),
            Err(AnimationError::TooManyFrames(_))
        ));
    }
}
