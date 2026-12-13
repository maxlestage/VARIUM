//! Téléchargements sur iPadOS (dictionnaires Hunspell, cours de la BCE) : une app
//! iOS ne peut pas lancer `curl` ; NSURLSession fait la requête, le fil appelant
//! attend la réponse (jamais le fil principal).

use std::sync::{Mutex, mpsc};
use std::time::Duration;

use block2::RcBlock;
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSString, NSURL, NSURLRequest, NSURLRequestCachePolicy,
    NSURLResponse, NSURLSession,
};

use crate::tr::tr;

/// Le contenu de `url` ; `delai` en secondes. Bloquant.
pub fn telecharger(url: &str, delai: f64) -> Result<Vec<u8>, String> {
    let adresse = NSURL::URLWithString(&NSString::from_str(url))
        .ok_or_else(|| trf!("Adresse invalide : {url}", url))?;
    let requete = NSURLRequest::requestWithURL_cachePolicy_timeoutInterval(
        &adresse,
        NSURLRequestCachePolicy::ReloadIgnoringLocalCacheData,
        delai,
    );
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(Some(tx));
    let fin = RcBlock::new(
        move |data: *mut NSData, reponse: *mut NSURLResponse, erreur: *mut NSError| {
            // SAFETY : pointeurs nuls ou valides le temps du rappel (NSURLSession).
            let (data, reponse, erreur) =
                unsafe { (data.as_ref(), reponse.as_ref(), erreur.as_ref()) };
            let res = match (erreur, data) {
                (Some(e), _) => Err(e.localizedDescription().to_string()),
                (None, None) => Err(tr("téléchargement interrompu").to_string()),
                (None, Some(d)) => {
                    let statut = reponse
                        .and_then(|r| r.downcast_ref::<NSHTTPURLResponse>())
                        .map_or(200, |r| r.statusCode());
                    if (200..300).contains(&statut) {
                        Ok(d.to_vec())
                    } else if statut == 404 {
                        Err(tr("fichier introuvable sur le serveur").to_string())
                    } else {
                        Err(trf!("le serveur a répondu {statut}", statut))
                    }
                }
            };
            if let Some(tx) = tx.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = tx.send(res);
            }
        },
    );
    let session = NSURLSession::sharedSession();
    // SAFETY : requête valide ; le bloc est copié et appelé une fois (fil de la session).
    let tache = unsafe { session.dataTaskWithRequest_completionHandler(&requete, &fin) };
    tache.resume();
    rx.recv_timeout(Duration::from_secs_f64(delai + 15.0))
        .unwrap_or_else(|_| Err(tr("délai dépassé (connexion trop lente ?)").to_string()))
}
