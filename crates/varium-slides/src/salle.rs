//! « Lisible du fond de la salle » : la présentation vue depuis le dernier rang.
//!
//! On décrit la salle (distance du dernier rang, largeur de l'écran, lumière
//! allumée ou non) et chaque texte projeté est mesuré tel que le PDF le met en
//! page (y compris réduit pour tenir dans sa zone) : sa hauteur réelle sur
//! l'écran, la distance jusqu'à laquelle il se lit, et son contraste une fois
//! délavé par la lumière de la salle.
//!
//! La règle de lecture est celle des métiers de l'audiovisuel : une lettre
//! capitale se lit jusqu'à environ [`FACTEUR_LECTURE`] fois sa hauteur
//! (un angle d'environ 17 minutes d'arc). Une capitale mesure environ 70 % de
//! la taille de la police.
//!
//! Comme la relecture, ce contrôle ne modifie rien : il rend la liste, et
//! [`Deck::agrandir_objet_pour_salle`] / [`Deck::contraster_objet`] corrigent
//! en un clic ce qui peut l'être sans toucher au thème.

use crate::geometrie::{body_size, subtitle_size, title_size};
use crate::texte::{contraste, luminance, readable_on};
use crate::{Deck, Layout, ObjectKind, Zone};

/// Une capitale se lit jusqu'à ce nombre de fois sa hauteur.
pub const FACTEUR_LECTURE: f32 = 200.0;

/// Hauteur d'une capitale, en fraction de la taille de la police.
const CAPITALE: f32 = 0.7;

/// En dessous de ce contraste (après la lumière de la salle), le texte se délave.
pub const CONTRASTE_SALLE: f32 = 3.0;

/// Lumière ambiante d'une salle éclairée, ajoutée à la luminance de tout l'écran
/// (le noir projeté n'est jamais plus sombre que l'écran éclairé par la salle).
const LUMIERE_SALLE: f32 = 0.1;

/// Nombre maximal de remarques rendues.
pub const MAX_REMARQUES_SALLE: usize = 300;

/// Taille de texte maximale proposée pour un objet (fraction de la hauteur).
const TAILLE_OBJET_MAX: f32 = 0.2;

/// Crans de la taille du texte du thème ([`Deck::text_scale`]) : normale,
/// grande, très grande, immense.
pub const ECHELLES_TEXTE: [f32; 4] = [1.0, 1.15, 1.3, 1.5];

/// Taille du texte du thème ramenée entre le premier et le dernier cran
/// (normale si elle n'est pas un nombre).
pub(crate) fn borne_echelle(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(ECHELLES_TEXTE[0], ECHELLES_TEXTE[ECHELLES_TEXTE.len() - 1])
    } else {
        1.0
    }
}

/// Ce qu'a fait [`Deck::adapter_a_la_salle`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdaptationSalle {
    /// Taille du texte du thème avant et après.
    pub echelle_avant: f32,
    pub echelle_apres: f32,
    /// Nombre de formes dont le texte a été agrandi.
    pub objets: usize,
    /// Textes du thème encore trop petits (trop longs pour leur zone : à
    /// raccourcir ou à répartir sur deux diapositives).
    pub restent: usize,
}

impl AdaptationSalle {
    /// Vrai si la présentation a changé.
    pub fn a_change(&self) -> bool {
        self.echelle_apres != self.echelle_avant || self.objets > 0
    }
}

/// Salles types, pour ne pas avoir à mesurer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SalleType {
    /// Petite salle de réunion : dernier rang à 4 m, écran de 1,8 m.
    Reunion,
    /// Salle de classe ou de formation : 7 m, écran de 2,5 m.
    Classe,
    /// Amphithéâtre ou salle des fêtes : 20 m, écran de 7 m.
    Amphitheatre,
}

impl SalleType {
    pub const ALL: [SalleType; 3] = [
        SalleType::Reunion,
        SalleType::Classe,
        SalleType::Amphitheatre,
    ];

    /// Libellé français (l'interface le traduit).
    pub fn label(self) -> &'static str {
        match self {
            SalleType::Reunion => "Salle de réunion",
            SalleType::Classe => "Salle de classe",
            SalleType::Amphitheatre => "Amphithéâtre",
        }
    }

    /// Les mesures de la salle type (lumière éteinte).
    pub fn salle(self) -> Salle {
        let (distance, ecran) = match self {
            SalleType::Reunion => (4.0, 1.8),
            SalleType::Classe => (7.0, 2.5),
            SalleType::Amphitheatre => (20.0, 7.0),
        };
        Salle {
            distance,
            ecran,
            eclairee: false,
        }
    }
}

/// La salle où l'on présente.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Salle {
    /// Distance entre l'écran et le dernier rang, en mètres.
    pub distance: f32,
    /// Largeur de l'image projetée, en mètres.
    pub ecran: f32,
    /// Lumière allumée pendant la présentation (le projecteur se délave).
    pub eclairee: bool,
}

impl Default for Salle {
    fn default() -> Self {
        SalleType::Classe.salle()
    }
}

impl Salle {
    /// Les mesures ramenées à des valeurs raisonnables (une saisie absurde, nulle
    /// ou non finie ne fait ni paniquer ni signaler n'importe quoi).
    pub fn bornee(self) -> Salle {
        let borne = |v: f32, min: f32, max: f32, defaut: f32| {
            if v.is_finite() {
                v.clamp(min, max)
            } else {
                defaut
            }
        };
        Salle {
            distance: borne(self.distance, 0.5, 200.0, 8.0),
            ecran: borne(self.ecran, 0.2, 50.0, 2.5),
            eclairee: self.eclairee,
        }
    }

    /// Largeur que doit avoir l'aperçu, en points d'écran, pour qu'on le voie, à
    /// 60 cm de son propre écran, sous le même angle que l'écran de la salle
    /// depuis le dernier rang (un point d'interface vaut environ 0,265 mm).
    pub fn largeur_apercu(self) -> f32 {
        let s = self.bornee();
        (s.ecran / s.distance * 0.6 / 0.000_265).clamp(40.0, 2000.0)
    }
}

/// Un texte de la diapositive : une zone du thème, ou le texte d'un objet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endroit {
    Zone(Zone),
    /// Objet `n` de la diapositive (part de 0).
    Objet(usize),
}

/// Ce que le dernier rang ne verrait pas bien. `diapo` part de 0.
#[derive(Debug, Clone, PartialEq)]
pub enum RemarqueSalle {
    /// Le texte est trop petit pour la distance : ses capitales mesurent
    /// `hauteur_mm` millimètres sur l'écran et se lisent jusqu'à `jusqu_a` mètres.
    TropPetit {
        diapo: usize,
        endroit: Endroit,
        hauteur_mm: f32,
        jusqu_a: f32,
    },
    /// Le texte se délave : contraste `ratio` (de 1 à 21) avec son fond, dans la
    /// lumière de la salle.
    PeuContraste {
        diapo: usize,
        endroit: Endroit,
        ratio: f32,
    },
}

impl RemarqueSalle {
    pub fn diapo(&self) -> usize {
        match self {
            RemarqueSalle::TropPetit { diapo, .. } | RemarqueSalle::PeuContraste { diapo, .. } => {
                *diapo
            }
        }
    }

    pub fn endroit(&self) -> Endroit {
        match self {
            RemarqueSalle::TropPetit { endroit, .. }
            | RemarqueSalle::PeuContraste { endroit, .. } => *endroit,
        }
    }
}

/// Résultat de [`Deck::lisibilite`].
#[derive(Debug, Clone, PartialEq)]
pub struct Lisibilite {
    /// La salle mesurée (bornée).
    pub salle: Salle,
    /// Distance jusqu'à laquelle tout le texte projeté se lit, en mètres
    /// (`None` : aucun texte).
    pub distance_max: Option<f32>,
    /// Les textes à revoir, classés par diapositive.
    pub remarques: Vec<RemarqueSalle>,
}

/// Contraste entre deux couleurs, délavé par la lumière de la salle.
fn contraste_salle(a: [u8; 3], b: [u8; 3], eclairee: bool) -> f32 {
    if !eclairee {
        return contraste(a, b);
    }
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05 + LUMIERE_SALLE) / (la.min(lb) + 0.05 + LUMIERE_SALLE)
}

/// Vrai si une ligne de la source est une ligne de tableau (texte réduit).
fn a_un_tableau(src: &str) -> bool {
    src.lines().any(|l| l.trim_start().starts_with('|'))
}

/// Un texte mesuré : où, taille (fraction de la hauteur de la diapositive),
/// couleur et fonds (le pire contraste compte).
struct Mesure {
    endroit: Endroit,
    taille: f32,
    encre: [u8; 3],
    fonds: Vec<[u8; 3]>,
}

impl Deck {
    /// Mesure la lisibilité de chaque texte projeté depuis le dernier rang de la
    /// salle. Le pied de page et les numéros, décoratifs, ne sont pas comptés.
    pub fn lisibilite(&self, salle: Salle) -> Lisibilite {
        let salle = salle.bornee();
        let hauteur_ecran = salle.ecran / self.aspect.ratio();
        // Distance de lecture d'un texte de taille `t` (fraction de la hauteur).
        let portee = |t: f32| t * CAPITALE * hauteur_ecran * FACTEUR_LECTURE;
        let ajustements = crate::pdf::ajustements(self);
        let mut distance_max: Option<f32> = None;
        let mut remarques = Vec::new();

        for (i, s) in self.slides.iter().enumerate() {
            let pal = self.slide_palette(i);
            let mut mesures: Vec<Mesure> = Vec::new();
            for (zone, a) in ajustements.get(i).map(Vec::as_slice).unwrap_or(&[]) {
                let (base, encre) = match zone {
                    Zone::Titre => (title_size(s.layout), pal.title),
                    // L'auteur d'une citation signe, comme le pied de page : il
                    // n'a pas à se lire du fond de la salle.
                    Zone::SousTitre if s.layout == Layout::Quote => continue,
                    Zone::SousTitre => (subtitle_size(s.layout), pal.muted),
                    Zone::Contenu | Zone::Colonne2 => {
                        let src = if *zone == Zone::Contenu {
                            &s.body
                        } else {
                            &s.body2
                        };
                        let encre = if s.layout == Layout::Quote {
                            pal.title
                        } else {
                            pal.text
                        };
                        let tableau = if a_un_tableau(src) { 0.85 } else { 1.0 };
                        (body_size(s.layout) * tableau, encre)
                    }
                };
                let base = base * self.echelle_texte();
                let echelle = if a.echelle.is_finite() {
                    a.echelle.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                mesures.push(Mesure {
                    endroit: Endroit::Zone(*zone),
                    taille: base * echelle,
                    encre,
                    fonds: vec![pal.background],
                });
            }
            for (k, o) in s.objects.iter().enumerate() {
                let forme = matches!(
                    o.kind,
                    ObjectKind::Rect | ObjectKind::RoundRect | ObjectKind::Ellipse
                );
                if !forme || o.text.trim().is_empty() || !o.text_size.is_finite() {
                    continue;
                }
                let fonds = match (&o.gradient, o.fill) {
                    (Some(g), _) if !g.stops.is_empty() => {
                        g.stops.iter().map(|a| a.color).collect()
                    }
                    (_, Some(f)) => vec![f],
                    _ => vec![pal.background],
                };
                mesures.push(Mesure {
                    endroit: Endroit::Objet(k),
                    taille: o.text_size.max(0.0),
                    encre: o.text_ink(&pal),
                    fonds,
                });
            }
            for m in mesures {
                let jusqu_a = portee(m.taille);
                distance_max = Some(distance_max.map_or(jusqu_a, |d: f32| d.min(jusqu_a)));
                if jusqu_a < salle.distance {
                    remarques.push(RemarqueSalle::TropPetit {
                        diapo: i,
                        endroit: m.endroit,
                        hauteur_mm: m.taille * CAPITALE * hauteur_ecran * 1000.0,
                        jusqu_a,
                    });
                }
                let ratio = m
                    .fonds
                    .iter()
                    .map(|f| contraste_salle(m.encre, *f, salle.eclairee))
                    .fold(f32::INFINITY, f32::min);
                if ratio < CONTRASTE_SALLE {
                    remarques.push(RemarqueSalle::PeuContraste {
                        diapo: i,
                        endroit: m.endroit,
                        ratio,
                    });
                }
            }
            if remarques.len() >= MAX_REMARQUES_SALLE {
                break;
            }
        }
        remarques.truncate(MAX_REMARQUES_SALLE);
        Lisibilite {
            salle,
            distance_max,
            remarques,
        }
    }

    /// Taille du texte du thème, bornée (1 = normale).
    pub fn echelle_texte(&self) -> f32 {
        borne_echelle(self.text_scale)
    }

    /// Si le texte de la forme `k` de la diapositive `i` ne se lit pas depuis le
    /// dernier rang : la taille minimale à lui donner (fraction de la hauteur).
    /// `None` si elle se lit, n'a pas de texte ou n'existe pas.
    pub fn objet_trop_petit(&self, i: usize, k: usize, salle: Salle) -> Option<f32> {
        let o = self.slides.get(i)?.objects.get(k)?;
        let forme = matches!(
            o.kind,
            ObjectKind::Rect | ObjectKind::RoundRect | ObjectKind::Ellipse
        );
        if !forme || o.text.trim().is_empty() || !o.text_size.is_finite() {
            return None;
        }
        let salle = salle.bornee();
        let hauteur_ecran = salle.ecran / self.aspect.ratio();
        let portee = o.text_size.max(0.0) * CAPITALE * hauteur_ecran * FACTEUR_LECTURE;
        (portee < salle.distance).then(|| self.taille_pour_salle(salle))
    }

    /// « Adapter le thème à la salle » : monte la taille du texte du thème au
    /// premier cran où tous ses textes se lisent du dernier rang (sinon à celui
    /// qui en laisse le moins de trop petits, les textes réduits pour tenir dans
    /// leur zone ne grandissant plus), sans jamais la baisser, puis agrandit le
    /// texte des formes trop petit.
    pub fn adapter_a_la_salle(&mut self, salle: Salle) -> AdaptationSalle {
        let avant = self.echelle_texte();
        let trop_petits = |d: &Deck| {
            d.lisibilite(salle)
                .remarques
                .iter()
                .filter(|r| {
                    matches!(
                        r,
                        RemarqueSalle::TropPetit {
                            endroit: Endroit::Zone(_),
                            ..
                        }
                    )
                })
                .count()
        };
        let mut meilleur = (trop_petits(self), avant);
        if meilleur.0 > 0 {
            for &e in ECHELLES_TEXTE.iter().filter(|&&e| e > avant) {
                let mut essai = self.clone();
                essai.text_scale = e;
                let n = trop_petits(&essai);
                if n < meilleur.0 {
                    meilleur = (n, e);
                }
                if n == 0 {
                    break;
                }
            }
        }
        if meilleur.1 != avant {
            self.text_scale = meilleur.1;
        }
        let mut objets = 0;
        for i in 0..self.slides.len() {
            for k in 0..self.slides[i].objects.len() {
                if self.objet_trop_petit(i, k, salle).is_some()
                    && self.agrandir_objet_pour_salle(i, k, salle)
                {
                    objets += 1;
                }
            }
        }
        AdaptationSalle {
            echelle_avant: avant,
            echelle_apres: self.echelle_texte(),
            objets,
            restent: meilleur.0,
        }
    }

    /// Taille de texte d'objet (fraction de la hauteur) qui se lit depuis le
    /// dernier rang, avec une petite marge, arrondie au demi-pourcent supérieur.
    pub fn taille_pour_salle(&self, salle: Salle) -> f32 {
        let salle = salle.bornee();
        let hauteur_ecran = salle.ecran / self.aspect.ratio();
        let t = salle.distance / (CAPITALE * hauteur_ecran * FACTEUR_LECTURE) * 1.05;
        ((t * 200.0).ceil() / 200.0).min(TAILLE_OBJET_MAX)
    }

    /// Agrandit le texte de l'objet `k` de la diapositive `i` pour qu'il se lise
    /// depuis le dernier rang. Faux si rien n'a changé (objet absent, texte déjà
    /// assez grand).
    pub fn agrandir_objet_pour_salle(&mut self, i: usize, k: usize, salle: Salle) -> bool {
        let t = self.taille_pour_salle(salle);
        match self.slides.get_mut(i).and_then(|s| s.objects.get_mut(k)) {
            Some(o) if o.text_size.is_nan() || o.text_size < t => {
                o.text_size = t;
                true
            }
            _ => false,
        }
    }

    /// Donne au texte de l'objet `k` de la diapositive `i` la couleur la plus
    /// lisible sur son fond (blanc ou presque noir). Faux si rien n'a changé.
    pub fn contraster_objet(&mut self, i: usize, k: usize) -> bool {
        let pal = self.slide_palette(i);
        let Some(o) = self.slides.get_mut(i).and_then(|s| s.objects.get_mut(k)) else {
            return false;
        };
        let fond = match (&o.gradient, o.fill) {
            (Some(g), _) if !g.stops.is_empty() => {
                // La couleur moyenne des arrêts.
                let n = g.stops.len() as u32;
                let somme = g.stops.iter().fold([0u32; 3], |acc, a| {
                    [
                        acc[0] + a.color[0] as u32,
                        acc[1] + a.color[1] as u32,
                        acc[2] + a.color[2] as u32,
                    ]
                });
                [
                    (somme[0] / n) as u8,
                    (somme[1] / n) as u8,
                    (somme[2] / n) as u8,
                ]
            }
            (_, Some(f)) => f,
            _ => pal.background,
        };
        let encre = readable_on(fond);
        if o.text_ink(&pal) == encre {
            return false;
        }
        o.text_color = Some(encre);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Frame, Gradient, GradientStop, Object, Slide};

    fn diapo(title: &str, body: &str) -> Slide {
        Slide {
            title: title.into(),
            body: body.into(),
            ..Slide::new(Layout::TitleContent)
        }
    }

    fn deck(slides: Vec<Slide>) -> Deck {
        Deck {
            slides,
            ..Deck::new()
        }
    }

    fn texte(text: &str, taille: f32) -> Object {
        Object {
            kind: ObjectKind::Rect,
            frame: Frame::new(0.1, 0.3, 0.5, 0.2),
            fill: Some([255, 255, 255]),
            text: text.into(),
            text_size: taille,
            ..Object::default()
        }
    }

    #[test]
    fn l_exemple_dans_les_salles_types() {
        let d = Deck::sample();
        for t in SalleType::ALL {
            let l = d.lisibilite(t.salle());
            assert!(l.remarques.is_empty(), "{t:?} : {:?}", l.remarques);
            assert!(l.distance_max.is_some_and(|m| m >= t.salle().distance));
        }
        // Plus loin, le tableau (texte réduit à 85 %) devient le premier trop petit.
        let l = d.lisibilite(Salle {
            distance: 7.7,
            ..SalleType::Classe.salle()
        });
        assert!(
            matches!(
                l.remarques.as_slice(),
                [RemarqueSalle::TropPetit {
                    diapo: 4,
                    endroit: Endroit::Zone(Zone::Contenu),
                    ..
                }]
            ),
            "{:?}",
            l.remarques
        );
    }

    #[test]
    fn distance_de_lecture_du_contenu() {
        // Contenu 4,5 % de la hauteur, écran 16:9 de 2,5 m : 1,406 m de haut,
        // capitales de 4,4 cm, lisibles jusqu'à 8,9 m environ.
        let d = deck(vec![diapo("Titre", "- un point")]);
        let l = d.lisibilite(Salle {
            distance: 12.0,
            ecran: 2.5,
            eclairee: false,
        });
        let contenu = l
            .remarques
            .iter()
            .find_map(|r| match r {
                RemarqueSalle::TropPetit {
                    endroit: Endroit::Zone(Zone::Contenu),
                    hauteur_mm,
                    jusqu_a,
                    ..
                } => Some((*hauteur_mm, *jusqu_a)),
                _ => None,
            })
            .expect("contenu trop petit à 12 m");
        assert!((contenu.0 - 44.3).abs() < 1.0, "{contenu:?}");
        assert!((contenu.1 - 8.86).abs() < 0.1, "{contenu:?}");
        // Le titre, plus grand, se lit encore.
        assert!(
            !l.remarques
                .iter()
                .any(|r| r.endroit() == Endroit::Zone(Zone::Titre))
        );
        assert!((l.distance_max.unwrap() - contenu.1).abs() < 1e-3);
        // Plus près, tout va bien.
        let l = d.lisibilite(Salle {
            distance: 8.0,
            ..l.salle
        });
        assert!(l.remarques.is_empty(), "{:?}", l.remarques);
    }

    #[test]
    fn texte_reduit_pour_tenir_compte_reduit() {
        let long = (0..14)
            .map(|i| format!("- Point {i} avec quelques mots de plus"))
            .collect::<Vec<_>>()
            .join("\n");
        let d = deck(vec![diapo("Juste", &long)]);
        let l = d.lisibilite(SalleType::Classe.salle());
        assert!(
            l.remarques.iter().any(|r| matches!(
                r,
                RemarqueSalle::TropPetit {
                    diapo: 0,
                    endroit: Endroit::Zone(Zone::Contenu),
                    ..
                }
            )),
            "{:?}",
            l.remarques
        );
    }

    #[test]
    fn objets_trop_petits_et_correction() {
        let mut s = diapo("Objets", "");
        s.objects.push(texte("Petit texte", 0.02));
        s.objects.push(texte("Grand texte", 0.08));
        // Une image et une forme sans texte ne comptent pas.
        s.objects.push(Object {
            kind: ObjectKind::Image,
            text_size: 0.001,
            text: "x".into(),
            ..Object::default()
        });
        s.objects.push(texte("", 0.001));
        let mut d = deck(vec![s]);
        let salle = SalleType::Classe.salle();
        let l = d.lisibilite(salle);
        let objets: Vec<_> = l
            .remarques
            .iter()
            .filter_map(|r| match r.endroit() {
                Endroit::Objet(k) => Some(k),
                _ => None,
            })
            .collect();
        assert_eq!(objets, vec![0]);
        assert!(d.agrandir_objet_pour_salle(0, 0, salle));
        let t = d.slides[0].objects[0].text_size;
        assert!((0.035..=TAILLE_OBJET_MAX).contains(&t), "{t}");
        assert!(!d.agrandir_objet_pour_salle(0, 0, salle));
        assert!(!d.agrandir_objet_pour_salle(0, 9, salle));
        assert!(!d.agrandir_objet_pour_salle(7, 0, salle));
        assert!(d.lisibilite(salle).remarques.is_empty());
    }

    #[test]
    fn contraste_dans_une_salle_eclairee() {
        let mut s = diapo("Gris", "");
        let mut o = texte("Gris clair sur blanc", 0.08);
        o.text_color = Some([140, 140, 140]);
        s.objects.push(o);
        let mut d = deck(vec![s]);
        let sombre = Salle {
            eclairee: false,
            ..SalleType::Reunion.salle()
        };
        let eclairee = Salle {
            eclairee: true,
            ..sombre
        };
        // #8c8c8c sur blanc : 3,4 dans le noir, délavé sous 3 lumière allumée.
        assert!(d.lisibilite(sombre).remarques.is_empty());
        let r = d.lisibilite(eclairee).remarques;
        assert!(
            matches!(r.as_slice(), [RemarqueSalle::PeuContraste { diapo: 0, endroit: Endroit::Objet(0), ratio }] if *ratio < CONTRASTE_SALLE),
            "{r:?}"
        );
        assert!(d.contraster_objet(0, 0));
        assert!(!d.contraster_objet(0, 0));
        assert!(d.lisibilite(eclairee).remarques.is_empty());
    }

    #[test]
    fn degrade_le_pire_arret_compte() {
        let mut s = diapo("Dégradé", "");
        let mut o = texte("Sur un dégradé", 0.08);
        o.text_color = Some([255, 255, 255]);
        o.gradient = Some(Gradient {
            radial: false,
            angle: 0.0,
            stops: vec![
                GradientStop {
                    pos: 0.0,
                    color: [0, 0, 80],
                },
                GradientStop {
                    pos: 1.0,
                    color: [250, 250, 240],
                },
            ],
        });
        s.objects.push(o);
        let mut d = deck(vec![s]);
        let r = d.lisibilite(SalleType::Reunion.salle()).remarques;
        assert!(
            matches!(r.as_slice(), [RemarqueSalle::PeuContraste { .. }]),
            "{r:?}"
        );
        // La correction choisit la couleur lisible sur la moyenne du dégradé.
        assert!(d.contraster_objet(0, 0));
        assert_ne!(d.slides[0].objects[0].text_color, Some([255, 255, 255]));
    }

    #[test]
    fn mesures_absurdes_sans_panique() {
        let mut d = Deck::sample();
        for salle in [
            Salle {
                distance: f32::NAN,
                ecran: 0.0,
                eclairee: true,
            },
            Salle {
                distance: -3.0,
                ecran: f32::INFINITY,
                eclairee: false,
            },
            Salle {
                distance: 1e9,
                ecran: 1e-9,
                eclairee: true,
            },
        ] {
            let l = d.lisibilite(salle);
            assert!(l.salle.distance.is_finite() && l.salle.ecran > 0.0);
            assert!(salle.largeur_apercu().is_finite());
            let t = d.taille_pour_salle(salle);
            assert!(t.is_finite() && t > 0.0 && t <= TAILLE_OBJET_MAX);
        }
        let mut o = texte("NaN", f32::NAN);
        o.text_size = f32::NAN;
        d.slides[0].objects.push(o);
        let _ = d.lisibilite(Salle::default());
        d.slides.clear();
        let l = d.lisibilite(Salle::default());
        assert!(l.remarques.is_empty() && l.distance_max.is_none());
    }

    #[test]
    fn apercu_sous_le_meme_angle() {
        // 2,5 m vus à 7 m ≈ 21,4 cm vus à 60 cm ≈ 809 points.
        let w = SalleType::Classe.salle().largeur_apercu();
        assert!((w - 808.6).abs() < 2.0, "{w}");
        assert!(
            SalleType::Amphitheatre.salle().largeur_apercu()
                < SalleType::Reunion.salle().largeur_apercu()
        );
    }

    #[test]
    fn taille_du_texte_dans_le_fichier() {
        // Un ancien fichier, sans la taille du texte : normale.
        let ancien = Deck::sample().to_json().replace("\"text_scale\"", "\"x\"");
        let d = Deck::from_json(&ancien).expect("ancien fichier");
        assert_eq!(d.text_scale, 1.0);
        // Normale : rien d'écrit ; sinon relue à l'identique.
        assert!(!d.to_json().contains("text_scale"));
        let mut grand = d.clone();
        grand.text_scale = 1.3;
        assert_eq!(Deck::from_json(&grand.to_json()).unwrap(), grand);
        // Valeurs abîmées : bornées, jamais de panique.
        for (v, attendu) in [
            ("\"abc\"", 1.0),
            ("null", 1.0),
            ("9", 1.5),
            ("-4", 1.0),
            ("\"1,15\"", 1.15),
        ] {
            let json = grand.to_json().replace("1.3", v);
            let relu = Deck::from_json(&json).expect(v);
            assert_eq!(relu.echelle_texte(), attendu, "{v}");
        }
        let mut abime = d;
        abime.text_scale = f32::NAN;
        assert_eq!(abime.echelle_texte(), 1.0);
        let _ = abime.lisibilite(Salle::default());
        let _ = abime.to_pdf();
    }

    #[test]
    fn la_taille_du_texte_agrandit_tous_les_exports() {
        let normal = Deck::sample();
        let mut grand = normal.clone();
        grand.text_scale = 1.5;
        assert_ne!(normal.to_html(), grand.to_html());
        assert_ne!(normal.to_pdf(), grand.to_pdf());
        assert_ne!(normal.to_odp(), grand.to_odp());
        // Le titre de la première diapositive se lit 1,5 fois plus loin.
        let portee = |d: &Deck| {
            d.lisibilite(Salle {
                distance: 0.5,
                ..SalleType::Classe.salle()
            })
            .distance_max
            .unwrap()
        };
        assert!(portee(&grand) > portee(&normal));
    }

    #[test]
    fn adapter_le_theme_a_la_salle() {
        // Un peu plus loin que la salle de classe, le tableau de l'exemple ne se
        // lit plus : un cran suffit.
        let salle = Salle {
            distance: 7.7,
            ..SalleType::Classe.salle()
        };
        let mut d = Deck::sample();
        assert!(!d.lisibilite(salle).remarques.is_empty());
        let a = d.adapter_a_la_salle(salle);
        assert_eq!((a.echelle_avant, a.echelle_apres), (1.0, 1.15));
        assert_eq!((a.objets, a.restent), (0, 0));
        assert!(a.a_change());
        assert!(d.lisibilite(salle).remarques.is_empty());
        // Une deuxième fois : plus rien à faire.
        let b = d.adapter_a_la_salle(salle);
        assert!(!b.a_change());
        assert_eq!(b.echelle_apres, 1.15);
        // Dans une petite salle, on ne baisse jamais la taille choisie.
        let c = d.adapter_a_la_salle(SalleType::Reunion.salle());
        assert!(!c.a_change());
        assert_eq!(d.text_scale, 1.15);
    }

    #[test]
    fn adapter_agrandit_les_formes() {
        let amphi = SalleType::Amphitheatre.salle();
        let mut d = deck(vec![diapo("Titre", "Court")]);
        d.slides[0].objects.push(texte("Petit", 0.02));
        d.slides[0].objects.push(texte("Grand", 0.15));
        d.slides[0].objects.push(texte("", 0.01));
        let min = d.objet_trop_petit(0, 0, amphi).expect("trop petit");
        assert_eq!(min, d.taille_pour_salle(amphi));
        assert_eq!(d.objet_trop_petit(0, 1, amphi), None);
        assert_eq!(d.objet_trop_petit(0, 2, amphi), None, "sans texte");
        assert_eq!(d.objet_trop_petit(0, 9, amphi), None);
        assert_eq!(d.objet_trop_petit(5, 0, amphi), None);
        let a = d.adapter_a_la_salle(amphi);
        assert_eq!(a.objets, 1);
        assert_eq!(d.slides[0].objects[0].text_size, min);
        assert_eq!(d.slides[0].objects[1].text_size, 0.15);
        assert_eq!(d.objet_trop_petit(0, 0, amphi), None);
        assert!(
            !d.lisibilite(amphi)
                .remarques
                .iter()
                .any(|r| r.endroit() == Endroit::Objet(0))
        );
    }

    #[test]
    fn un_texte_trop_long_reste_signale() {
        // Un contenu qui remplit déjà sa zone ne grandit plus : on le dit.
        let long = (0..14)
            .map(|i| format!("- Point numéro {i} avec un peu de texte"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut d = deck(vec![diapo("Titre", &long)]);
        let amphi = SalleType::Amphitheatre.salle();
        let a = d.adapter_a_la_salle(amphi);
        assert!(a.restent > 0, "{a:?}");
        assert!(a.echelle_apres >= a.echelle_avant);
    }
}
