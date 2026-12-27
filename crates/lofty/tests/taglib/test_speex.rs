use crate::util::get_file;

use lofty::file::AudioFile;
use lofty::ogg::SpeexFile;

#[test_log::test]
fn test_audio_properties() {
	let f = get_file::<SpeexFile>("tests/taglib/data/empty.spx");

	assert_eq!(f.properties().duration().as_secs(), 3);
	assert_eq!(f.properties().duration().as_millis(), 3685);
	assert_eq!(f.properties().audio_bitrate(), 53);
	assert_eq!(f.properties().nominal_bitrate(), -1);
	assert_eq!(f.properties().channels(), 2);
	assert_eq!(f.properties().sample_rate(), 44100);
}
