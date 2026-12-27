use crate::ape::{ApeFile, ApeProperties};
use crate::config::ParseOptions;
use crate::file::AudioFile;
use crate::flac::{FlacFile, FlacProperties};
use crate::iff::aiff::{AiffFile, AiffProperties};
use crate::iff::wav::{WavFile, WavFormat, WavProperties};
use crate::mp4::{AudioObjectType, Mp4Codec, Mp4File, Mp4Properties};
use crate::mpeg::{ChannelMode, Layer, MpegFile, MpegProperties, MpegVersion};
use crate::ogg::{
	OpusFile, OpusProperties, SpeexFile, SpeexProperties, VorbisFile, VorbisProperties,
};
use crate::properties::ChannelMask;
use crate::wavpack::{WavPackFile, WavPackProperties};

use std::fs::File;
use std::time::Duration;

// These values are taken from FFmpeg's ffprobe
// There is a chance they will be +/- 1, anything greater (for real world files)
// is an issue.

const AIFF_PROPERTIES: AiffProperties = AiffProperties {
	duration: Duration::from_millis(1428),
	overall_bitrate: 1542,
	audio_bitrate: 1536,
	sample_rate: 48000,
	sample_size: 16,
	channels: 2,
	compression_type: None,
};

const APE_PROPERTIES: ApeProperties = ApeProperties {
	version: 3990,
	duration: Duration::from_millis(1428),
	overall_bitrate: 361,
	audio_bitrate: 360,
	sample_rate: 48000,
	bit_depth: 16,
	channels: 2,
};

const FLAC_PROPERTIES: FlacProperties = FlacProperties {
	duration: Duration::from_millis(1428),
	overall_bitrate: 321,
	audio_bitrate: 275,
	sample_rate: 48000,
	bit_depth: 16,
	channels: 2,
	signature: 164_506_065_180_489_231_127_156_351_872_182_799_315,
};

const MP1_PROPERTIES: MpegProperties = MpegProperties {
	version: MpegVersion::V1,
	layer: Layer::Layer1,
	channel_mode: ChannelMode::Stereo,
	mode_extension: None,
	copyright: false,
	original: true,
	duration: Duration::from_millis(588), // FFmpeg reports 576, possibly an issue
	overall_bitrate: 384,                 // TODO: FFmpeg reports 392
	audio_bitrate: 384,
	sample_rate: 32000,
	channels: 2,
	emphasis: None,
};

const MP2_PROPERTIES: MpegProperties = MpegProperties {
	version: MpegVersion::V1,
	layer: Layer::Layer2,
	channel_mode: ChannelMode::Stereo,
	mode_extension: None,
	copyright: false,
	original: true,
	duration: Duration::from_millis(1440),
	overall_bitrate: 384,
	audio_bitrate: 384,
	sample_rate: 48000,
	channels: 2,
	emphasis: None,
};

const MP3_PROPERTIES: MpegProperties = MpegProperties {
	version: MpegVersion::V1,
	layer: Layer::Layer3,
	channel_mode: ChannelMode::Stereo,
	mode_extension: None,
	copyright: false,
	original: false,
	duration: Duration::from_millis(1464),
	overall_bitrate: 64,
	audio_bitrate: 62,
	sample_rate: 48000,
	channels: 2,
	emphasis: None,
};

fn expected_mp4_aac_properties() -> Mp4Properties {
	Mp4Properties {
		codec: Some(Mp4Codec::AAC),
		extended_audio_object_type: Some(AudioObjectType::AacLowComplexity),
		duration: Duration::from_millis(1449),
		overall_bitrate: Some(135),
		audio_bitrate: Some(124),
		sample_rate: Some(48000),
		bit_depth: None,
		channels: Some(2),
		drm_protected: false,
		ftyp: String::from("M4A "),
	}
}

fn expected_mp4_alac_properties() -> Mp4Properties {
	Mp4Properties {
		codec: Some(Mp4Codec::ALAC),
		extended_audio_object_type: None,
		duration: Duration::from_millis(1428),
		overall_bitrate: Some(331),
		audio_bitrate: Some(326),
		sample_rate: Some(48000),
		bit_depth: Some(16),
		channels: Some(2),
		drm_protected: false,
		ftyp: String::from("M4A "),
	}
}

fn expected_mp4_als_properties() -> Mp4Properties {
	Mp4Properties {
		codec: Some(Mp4Codec::AAC),
		extended_audio_object_type: Some(AudioObjectType::AudioLosslessCoding),
		duration: Duration::from_millis(1429),
		overall_bitrate: Some(1083),
		audio_bitrate: Some(1078),
		sample_rate: Some(48000),
		bit_depth: None,
		channels: Some(2),
		drm_protected: false,
		ftyp: String::from("mp42"),
	}
}

fn expected_mp4_flac_properties() -> Mp4Properties {
	Mp4Properties {
		codec: Some(Mp4Codec::FLAC),
		extended_audio_object_type: None,
		duration: Duration::from_millis(1428),
		overall_bitrate: Some(280),
		audio_bitrate: Some(275),
		sample_rate: Some(48000),
		bit_depth: Some(16),
		channels: Some(2),
		drm_protected: false,
		ftyp: String::from("isom"),
	}
}

// Properties verified with libmpcdec 1.2.2
const OPUS_PROPERTIES: OpusProperties = OpusProperties {
	duration: Duration::from_millis(1428),
	overall_bitrate: 120,
	audio_bitrate: 120,
	channels: 2,
	channel_mask: ChannelMask::stereo(),
	version: 1,
	input_sample_rate: 48000,
	output_gain: 0,
};

const SPEEX_PROPERTIES: SpeexProperties = SpeexProperties {
	duration: Duration::from_millis(1469),
	version: 1,
	sample_rate: 32000,
	mode: 2,
	channels: 2,
	vbr: false,
	overall_bitrate: 32,
	audio_bitrate: 29,
	nominal_bitrate: 29600,
};

const VORBIS_PROPERTIES: VorbisProperties = VorbisProperties {
	duration: Duration::from_millis(1451),
	overall_bitrate: 96,
	audio_bitrate: 112,
	sample_rate: 48000,
	channels: 2,
	version: 0,
	bitrate_maximum: 0,
	bitrate_nominal: 112_000,
	bitrate_minimum: 0,
};

const WAV_PROPERTIES: WavProperties = WavProperties {
	format: WavFormat::PCM,
	duration: Duration::from_millis(1428),
	overall_bitrate: 1542,
	audio_bitrate: 1536,
	sample_rate: 48000,
	bit_depth: 16,
	channels: 2,
	channel_mask: None,
};

const WAVPACK_PROPERTIES: WavPackProperties = WavPackProperties {
	version: 1040,
	duration: Duration::from_millis(1428),
	overall_bitrate: 598,
	audio_bitrate: 597,
	sample_rate: 48000,
	channels: 2,
	channel_mask: ChannelMask::stereo(),
	bit_depth: 16,
	lossless: true,
};

fn get_properties<T>(path: &str) -> T::Properties
where
	T: AudioFile,
	<T as AudioFile>::Properties: Clone,
{
	let mut f = File::open(path).unwrap();

	let audio_file = T::read_from(&mut f, ParseOptions::default()).unwrap();

	audio_file.properties().clone()
}

#[test_log::test]
fn aiff_properties() {
	assert_eq!(
		get_properties::<AiffFile>("tests/files/assets/minimal/full_test.aiff"),
		AIFF_PROPERTIES
	);
}

#[test_log::test]
fn ape_properties() {
	assert_eq!(
		get_properties::<ApeFile>("tests/files/assets/minimal/full_test.ape"),
		APE_PROPERTIES
	);
}

#[test_log::test]
fn flac_properties() {
	assert_eq!(
		get_properties::<FlacFile>("tests/files/assets/minimal/full_test.flac"),
		FLAC_PROPERTIES
	)
}

#[test_log::test]
fn mp1_properties() {
	assert_eq!(
		get_properties::<MpegFile>("tests/files/assets/minimal/full_test.mp1"),
		MP1_PROPERTIES
	)
}

#[test_log::test]
fn mp2_properties() {
	assert_eq!(
		get_properties::<MpegFile>("tests/files/assets/minimal/full_test.mp2"),
		MP2_PROPERTIES
	)
}

#[test_log::test]
fn mp3_properties() {
	assert_eq!(
		get_properties::<MpegFile>("tests/files/assets/minimal/full_test.mp3"),
		MP3_PROPERTIES
	)
}

#[test_log::test]
fn mp4_aac_properties() {
	assert_eq!(
		get_properties::<Mp4File>("tests/files/assets/minimal/m4a_codec_aac.m4a"),
		expected_mp4_aac_properties()
	)
}

#[test_log::test]
fn mp4_alac_properties() {
	assert_eq!(
		get_properties::<Mp4File>("tests/files/assets/minimal/m4a_codec_alac.m4a"),
		expected_mp4_alac_properties()
	)
}

#[test_log::test]
fn mp4_als_properties() {
	assert_eq!(
		get_properties::<Mp4File>("tests/files/assets/minimal/mp4_codec_als.mp4"),
		expected_mp4_als_properties()
	)
}

#[test_log::test]
fn mp4_flac_properties() {
	assert_eq!(
		get_properties::<Mp4File>("tests/files/assets/minimal/mp4_codec_flac.mp4"),
		expected_mp4_flac_properties()
	)
}

#[test_log::test]
fn opus_properties() {
	assert_eq!(
		get_properties::<OpusFile>("tests/files/assets/minimal/full_test.opus"),
		OPUS_PROPERTIES
	)
}

#[test_log::test]
fn speex_properties() {
	assert_eq!(
		get_properties::<SpeexFile>("tests/files/assets/minimal/full_test.spx"),
		SPEEX_PROPERTIES
	)
}

#[test_log::test]
fn vorbis_properties() {
	assert_eq!(
		get_properties::<VorbisFile>("tests/files/assets/minimal/full_test.ogg"),
		VORBIS_PROPERTIES
	)
}

#[test_log::test]
fn wav_properties() {
	assert_eq!(
		get_properties::<WavFile>("tests/files/assets/minimal/wav_format_pcm.wav"),
		WAV_PROPERTIES
	)
}

#[test_log::test]
fn wavpack_properties() {
	assert_eq!(
		get_properties::<WavPackFile>("tests/files/assets/minimal/full_test.wv"),
		WAVPACK_PROPERTIES
	)
}
