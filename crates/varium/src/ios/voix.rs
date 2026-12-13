//! « Lire à voix haute » sur iPadOS : AVSpeechSynthesizer, avec les voix de la
//! langue du document.
//!
//! Le lecteur de Documents (`doc_voix.rs`) lit phrase par phrase avec un processus
//! par phrase (`say`, `espeak-ng`…), qu'il attend (`try_wait`), arrête (`kill`)
//! et relance à la même phrase pour « Reprendre ». Une app iOS ne lance pas de
//! processus : ce module offre les mêmes noms (`Command`, `Child`, `Stdio`), et
//! chaque « processus » est un énoncé prononcé par le synthétiseur. La voix
//! (`-v fr-FR`) donne la langue ; le dernier argument est le texte.

use std::cell::RefCell;
use std::ffi::OsStr;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::{ExitStatus, Output};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, MainThreadMarker, define_class, msg_send};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayback,
    AVAudioSessionModeSpokenAudio, AVSpeechBoundary, AVSpeechSynthesisVoice, AVSpeechSynthesizer,
    AVSpeechSynthesizerDelegate, AVSpeechUtterance,
};
use objc2_foundation::{NSObject, NSString};

/// Numéro du dernier énoncé lancé, et du dernier terminé (ou annulé).
static LANCE: AtomicU64 = AtomicU64::new(0);
static TERMINE: AtomicU64 = AtomicU64::new(0);
/// L'énoncé en cours : son adresse et son numéro.
static EN_COURS: Mutex<Option<(usize, u64)>> = Mutex::new(None);

define_class!(
    // SAFETY : NSObject n'impose rien aux sous-classes ; pas de Drop.
    #[unsafe(super(NSObject))]
    #[name = "VariumDelegueVoix"]
    struct DelegueVoix;

    unsafe impl NSObjectProtocol for DelegueVoix {}

    unsafe impl AVSpeechSynthesizerDelegate for DelegueVoix {
        #[unsafe(method(speechSynthesizer:didFinishSpeechUtterance:))]
        fn fini(&self, _s: &AVSpeechSynthesizer, enonce: &AVSpeechUtterance) {
            terminer(enonce);
        }

        #[unsafe(method(speechSynthesizer:didCancelSpeechUtterance:))]
        fn annule(&self, _s: &AVSpeechSynthesizer, enonce: &AVSpeechUtterance) {
            terminer(enonce);
        }
    }
);

/// Un énoncé est fini : son « processus » se termine.
fn terminer(enonce: &AVSpeechUtterance) {
    let adresse = std::ptr::from_ref(enonce) as usize;
    let en_cours = *EN_COURS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((a, n)) = en_cours
        && a == adresse
    {
        TERMINE.fetch_max(n, Ordering::AcqRel);
        super::reveiller();
    }
}

thread_local! {
    /// Le synthétiseur et son délégué (fil principal).
    static SYNTHE: RefCell<Option<(Retained<AVSpeechSynthesizer>, Retained<DelegueVoix>)>> =
        const { RefCell::new(None) };
}

/// Le synthétiseur, créé au premier usage (avec la session audio « parole »).
fn synthe<R>(f: impl FnOnce(&AVSpeechSynthesizer) -> R) -> R {
    SYNTHE.with_borrow_mut(|s| {
        let (synthe, _) = s.get_or_insert_with(|| {
            // SAFETY : API AVFAudio documentées ; le délégué est gardé avec le
            // synthétiseur (référence faible).
            unsafe {
                let session = AVAudioSession::sharedInstance();
                if let (Some(categorie), Some(mode)) = (
                    AVAudioSessionCategoryPlayback,
                    AVAudioSessionModeSpokenAudio,
                ) {
                    let _ = session.setCategory_mode_options_error(
                        categorie,
                        mode,
                        AVAudioSessionCategoryOptions::DuckOthers,
                    );
                }
                let _ = session.setActive_error(true);
                let synthe = AVSpeechSynthesizer::new();
                let delegue: Retained<DelegueVoix> = msg_send![DelegueVoix::alloc(), init];
                synthe.setDelegate(Some(ProtocolObject::from_ref(&*delegue)));
                (synthe, delegue)
            }
        });
        f(synthe)
    })
}

/// Sans effet : il n'y a pas de flux à rediriger.
pub struct Stdio;

impl Stdio {
    pub fn null() -> Self {
        Self
    }
}

/// Ce qu'il faut dire, et dans quelle langue.
#[derive(Default)]
pub struct Command {
    texte: String,
    langue: Option<String>,
    attend_voix: bool,
}

impl Command {
    pub fn new(_programme: impl AsRef<OsStr>) -> Self {
        Self::default()
    }

    pub fn arg(&mut self, a: impl AsRef<OsStr>) -> &mut Self {
        let a = a.as_ref().to_string_lossy();
        if self.attend_voix {
            self.langue = Some(a.into_owned());
            self.attend_voix = false;
        } else if a == "-v" {
            self.attend_voix = true;
        } else {
            self.texte = a.into_owned();
        }
        self
    }

    pub fn args<I, S>(&mut self, args: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        for a in args {
            self.arg(a);
        }
        self
    }

    pub fn env(&mut self, _cle: impl AsRef<OsStr>, _valeur: impl AsRef<OsStr>) -> &mut Self {
        self
    }

    pub fn stdin(&mut self, _s: Stdio) -> &mut Self {
        self
    }

    pub fn stdout(&mut self, _s: Stdio) -> &mut Self {
        self
    }

    pub fn stderr(&mut self, _s: Stdio) -> &mut Self {
        self
    }

    /// Pas de programme externe sur iPadOS.
    pub fn output(&mut self) -> io::Result<Output> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Prononce le texte (fil principal).
    pub fn spawn(&mut self) -> io::Result<Child> {
        if MainThreadMarker::new().is_none() {
            return Err(io::Error::other(
                "AVSpeechSynthesizer : fil principal requis",
            ));
        }
        let texte = NSString::from_str(self.texte.trim());
        // SAFETY : chaînes valides ; voix nulle : celle du système.
        let enonce = unsafe {
            let enonce = AVSpeechUtterance::speechUtteranceWithString(&texte);
            let voix = self.langue.as_deref().and_then(|l| {
                AVSpeechSynthesisVoice::voiceWithLanguage(Some(&NSString::from_str(l)))
            });
            enonce.setVoice(voix.as_deref());
            enonce
        };
        let n = LANCE.fetch_add(1, Ordering::AcqRel) + 1;
        *EN_COURS.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Retained::as_ptr(&enonce) as usize, n));
        // SAFETY : énoncé valide, retenu par le synthétiseur.
        synthe(|s| unsafe { s.speakUtterance(&enonce) });
        Ok(Child {
            n,
            debut: Instant::now(),
        })
    }
}

/// Un énoncé en cours de lecture.
pub struct Child {
    n: u64,
    debut: Instant,
}

impl Child {
    fn fini(&self) -> bool {
        if TERMINE.load(Ordering::Acquire) >= self.n {
            return true;
        }
        // Filet : le délégué n'a rien dit, mais le synthétiseur se tait.
        self.debut.elapsed() > Duration::from_millis(1500)
            && MainThreadMarker::new().is_some()
            // SAFETY : simple lecture d'état.
            && !synthe(|s| unsafe { s.isSpeaking() })
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        Ok(self.fini().then(|| ExitStatus::from_raw(0)))
    }

    /// Arrête la lecture tout de suite.
    pub fn kill(&mut self) -> io::Result<()> {
        if !self.fini() && MainThreadMarker::new().is_some() {
            // SAFETY : arrêt immédiat, sans condition.
            synthe(|s| unsafe { s.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate) });
        }
        TERMINE.fetch_max(self.n, Ordering::AcqRel);
        Ok(())
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        Ok(ExitStatus::from_raw(0))
    }
}
