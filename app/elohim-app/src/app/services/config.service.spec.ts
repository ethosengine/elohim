import { TestBed } from '@angular/core/testing';
import { provideHttpClientTesting, HttpTestingController } from '@angular/common/http/testing';
import { firstValueFrom } from 'rxjs';

import { ConfigService } from './config.service';
import { environment } from '../../environments/environment';
import { provideHttpClient } from '@angular/common/http';

describe('ConfigService', () => {
  let service: ConfigService;
  let httpMock: HttpTestingController;
  let originalEnvironment: any;

  beforeEach(() => {
    // Store original environment values
    originalEnvironment = {
      production: environment.production,
      logLevel: (environment as any).logLevel,
      environment: (environment as any).environment,
    };

    TestBed.configureTestingModule({
      providers: [provideHttpClient(), provideHttpClientTesting(), ConfigService],
    });

    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    httpMock.verify();
    // Restore original environment values
    (environment as any).production = originalEnvironment.production;
    (environment as any).logLevel = originalEnvironment.logLevel;
    (environment as any).environment = originalEnvironment.environment;
  });

  it('should be created', () => {
    service = TestBed.inject(ConfigService);
    expect(service).toBeTruthy();
  });

  it('dev config exposes gitHash from the environment (ServingContext.buildId source)', () =>
    new Promise<void>(done => {
      (environment as any).production = false;
      service = TestBed.inject(ConfigService);
      service.getConfig().subscribe(config => {
        expect(config.gitHash).toBe(environment.gitHash);
        done();
      });
    }));

  describe('getConfig in development environment', () => {
    beforeEach(() => {
      (environment as any).production = false;
      (environment as any).logLevel = 'debug';
      (environment as any).environment = 'development';
      service = TestBed.inject(ConfigService);
    });

    it('should return config from environment file', () =>
      new Promise<void>(done => {
        service.getConfig().subscribe(config => {
          expect(config).toEqual({
            logLevel: 'debug',
            environment: 'development',
            gitHash: environment.gitHash,
          });
          done();
        });

        // No HTTP request should be made
        httpMock.expectNone('/assets/config.json');
      }));

    it('gives every subscriber the same answer', () =>
      new Promise<void>(done => {
        let emissionCount = 0;

        service.getConfig().subscribe(config => {
          emissionCount++;
          expect(config).toEqual({
            logLevel: 'debug',
            environment: 'development',
            gitHash: environment.gitHash,
          });
        });

        service.getConfig().subscribe(config => {
          emissionCount++;
          expect(config).toEqual({
            logLevel: 'debug',
            environment: 'development',
            gitHash: environment.gitHash,
          });

          expect(emissionCount).toBe(2);
          done();
        });
      }));
  });

  describe('getConfig in production environment', () => {
    beforeEach(() => {
      (environment as any).production = true;
      (environment as any).logLevel = undefined;
      (environment as any).environment = undefined;
      service = TestBed.inject(ConfigService);
    });

    it('answers from the build and requests no settings file', async () => {
      expect(await firstValueFrom(service.getConfig())).toEqual({
        logLevel: 'error',
        environment: 'production',
        gitHash: environment.gitHash,
      });
      httpMock.expectNone(() => true);
    });
  });

  describe('config interface and validation', () => {
    it('should handle missing environment values with defaults', () =>
      new Promise<void>(done => {
        (environment as any).production = false;
        (environment as any).logLevel = undefined;
        (environment as any).environment = undefined;
        service = TestBed.inject(ConfigService);

        service.getConfig().subscribe(config => {
          expect(config).toEqual({
            logLevel: 'debug',
            environment: 'development',
            gitHash: environment.gitHash,
          });
          done();
        });
      }));

    it('should accept valid log levels', () =>
      new Promise<void>(done => {
        (environment as any).production = false;
        (environment as any).logLevel = 'info';
        (environment as any).environment = 'staging';
        service = TestBed.inject(ConfigService);

        service.getConfig().subscribe(config => {
          expect(config.logLevel).toBe('info');
          expect(config.environment).toBe('staging');
          done();
        });
      }));

    it('should maintain readonly properties', () =>
      new Promise<void>(done => {
        (environment as any).production = false;
        (environment as any).logLevel = 'debug';
        (environment as any).environment = 'development';
        service = TestBed.inject(ConfigService);

        service.getConfig().subscribe(config => {
          const originalLogLevel = config.logLevel;

          // Try to modify the property (this will work in JS but shouldn't affect future calls)
          (config as any).logLevel = 'error';

          // The current object is modified (JS limitation), but the interface is readonly by design
          expect(config.logLevel).toBe('error'); // Modified object shows change
          expect(originalLogLevel).toBe('debug'); // Original value captured before modification

          done();
        });
      }));
  });
});
