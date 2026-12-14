use super::*;
use crate::timeline::MediaBin;

impl Studio {
    fn media_bins_editable(&mut self) -> bool {
        if self.saving {
            self.status = "Error: cannot change media bins while a project save is pending".into();
            return false;
        }
        true
    }

    pub fn create_media_bin(&mut self, name: String) -> Option<String> {
        if !self.media_bins_editable() {
            return None;
        }
        let id = self.allocate("bin");
        let before = self.revision;
        self.edit(Edit::AddMediaBin {
            bin: MediaBin {
                id: id.clone(),
                name,
            },
        });
        (self.revision != before).then_some(id)
    }

    pub fn rename_media_bin(&mut self, bin: String, name: String) {
        if self.media_bins_editable() {
            self.edit(Edit::RenameMediaBin { bin, name });
        }
    }

    pub fn remove_media_bin(&mut self, bin: String) {
        if self.media_bins_editable() {
            self.edit(Edit::RemoveMediaBin { bin });
        }
    }

    pub fn set_asset_bin(&mut self, asset: AssetId, bin: Option<String>) {
        if self.media_bins_editable() {
            self.edit(Edit::SetAssetBin {
                asset_id: asset,
                bin,
            });
        }
    }
}
